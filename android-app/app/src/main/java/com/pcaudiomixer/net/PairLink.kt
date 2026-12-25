package com.pcaudiomixer.net

import java.net.URI
import java.net.URISyntaxException

/** What the QR code in the PC's connection window contains. */
data class PairLink(val host: String, val port: Int, val code: String) {
    companion object {
        /** Null for anything but a complete pairing link of this version. */
        fun parse(link: String): PairLink? {
            val uri = try {
                URI(link)
            } catch (_: URISyntaxException) {
                return null
            }
            if (uri.scheme != "pcmixer" || uri.host != "pair") return null
            val values = uri.query.orEmpty().split('&').associate { it.substringBefore('=') to it.substringAfter('=', "") }
            if (values["v"] != "1") return null
            return PairLink(
                host = values["host"]?.takeIf { it.isNotEmpty() } ?: return null,
                port = values["port"]?.toPort() ?: return null,
                code = values["code"]?.takeIf { it.isPairingCode() } ?: return null,
            )
        }
    }
}

fun String.toPort(): Int? = toIntOrNull()?.takeIf { it in 1..65535 }

fun String.isPairingCode() = length == 6 && all { it in '0'..'9' }
