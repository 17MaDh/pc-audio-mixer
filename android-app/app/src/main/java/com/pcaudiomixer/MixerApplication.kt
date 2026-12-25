package com.pcaudiomixer

import android.app.Application
import android.os.Build
import android.provider.Settings.Global
import coil3.ImageLoader
import coil3.PlatformContext
import coil3.SingletonImageLoader
import coil3.network.okhttp.OkHttpNetworkFetcherFactory
import com.pcaudiomixer.data.SettingsStore
import com.pcaudiomixer.net.MixerClient
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import okhttp3.OkHttpClient

class MixerApplication : Application(), SingletonImageLoader.Factory {
    val http by lazy { OkHttpClient() }
    val store by lazy { SettingsStore(this) }

    /** How this tablet introduces itself to the PC. */
    val deviceName: String by lazy { Global.getString(contentResolver, Global.DEVICE_NAME) ?: Build.MODEL }

    val client by lazy {
        MixerClient(CoroutineScope(SupervisorJob() + Dispatchers.Default.limitedParallelism(1)), http, deviceName)
    }

    override fun newImageLoader(context: PlatformContext) = ImageLoader.Builder(context)
        .components { add(OkHttpNetworkFetcherFactory(callFactory = { http })) }
        .build()
}
