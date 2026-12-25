package com.pcaudiomixer.net

const val DEFAULT_PORT = 47800

data class PairedPc(
    val serverId: String,
    val name: String,
    val host: String,
    val port: Int,
    /** Proves to the PC that this tablet is paired. */
    val token: String,
) {
    val url get() = "http://$host:$port"

    /** The address changes with the icon, so an old picture is never reused. */
    fun iconUrl(appId: String, rev: String) = "$url/icons/$appId.png?v=$rev"

    // Keeps the token out of logs.
    override fun toString() = "PairedPc($name at $host:$port)"
}
