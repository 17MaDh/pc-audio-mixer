package com.pcaudiomixer.net

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import java.net.Inet4Address
import java.net.InetAddress
import kotlin.coroutines.resume
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine

data class FoundPc(val serverId: String, val name: String, val host: String, val port: Int)

/** The mixer servers on this network, updated while the flow is collected. */
fun Context.discoverPcs(): Flow<List<FoundPc>> = callbackFlow {
    val manager = getSystemService(NsdManager::class.java)
    val found = linkedMapOf<String, FoundPc>()
    val toResolve = Channel<NsdServiceInfo>(Channel.UNLIMITED)

    val listener = object : NsdManager.DiscoveryListener {
        override fun onServiceFound(service: NsdServiceInfo) {
            toResolve.trySend(service)
        }

        override fun onServiceLost(service: NsdServiceInfo) {
            launch {
                found -= service.serviceName
                send(found.values.toList())
            }
        }

        // Without discovery, the address can still be typed in.
        override fun onStartDiscoveryFailed(type: String, error: Int) = Unit
        override fun onStopDiscoveryFailed(type: String, error: Int) = Unit
        override fun onDiscoveryStarted(type: String) = Unit
        override fun onDiscoveryStopped(type: String) = Unit
    }

    trySend(emptyList())
    manager.discoverServices("_pcmixer._tcp", NsdManager.PROTOCOL_DNS_SD, listener)
    launch {
        // Older Android versions refuse to look up two services at once.
        for (service in toResolve) {
            val pc = manager.resolve(service)?.toFoundPc() ?: continue
            found[service.serviceName] = pc
            send(found.values.toList())
        }
    }
    awaitClose { manager.stopServiceDiscovery(listener) }
}

// The replacement needs Android 14. This one works everywhere.
@Suppress("DEPRECATION")
private suspend fun NsdManager.resolve(service: NsdServiceInfo): NsdServiceInfo? =
    suspendCancellableCoroutine { continuation ->
        resolveService(service, object : NsdManager.ResolveListener {
            override fun onServiceResolved(service: NsdServiceInfo) {
                if (continuation.isActive) continuation.resume(service)
            }

            override fun onResolveFailed(service: NsdServiceInfo, error: Int) {
                if (continuation.isActive) continuation.resume(null)
            }
        })
    }

private fun NsdServiceInfo.toFoundPc(): FoundPc? {
    fun text(key: String) = attributes[key]?.toString(Charsets.UTF_8)
    val address = addresses().firstOrNull { it is Inet4Address }?.hostAddress ?: return null
    return FoundPc(serverId = text("id") ?: return null, name = text("name") ?: serviceName, host = address, port = port)
}

@Suppress("DEPRECATION")
private fun NsdServiceInfo.addresses(): List<InetAddress> =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) hostAddresses else listOfNotNull(host)
