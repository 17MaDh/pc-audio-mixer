package com.pcaudiomixer.data

import androidx.compose.runtime.Immutable
import kotlinx.serialization.Serializable

/** Strip ID for Windows' own sounds, which cannot be routed. */
const val SYSTEM_SOUNDS_ID = "system-sounds"

@Immutable
@Serializable
data class Level(val volume: Float, val muted: Boolean)

@Immutable
@Serializable
data class Device(
    val id: String,
    val name: String,
    val flow: String,
    /** Null if the device has none, or the PC runs an older version. */
    val spatial: Spatial? = null,
) {
    val isOutput get() = flow == FLOW_OUTPUT

    companion object {
        const val FLOW_OUTPUT = "output"
        const val FLOW_INPUT = "input"
    }
}

/** The spatial sound setting of an output. A null [format] is off. */
@Immutable
@Serializable
data class Spatial(val format: String? = null, val formats: List<SpatialFormat> = emptyList())

@Immutable
@Serializable
data class SpatialFormat(val id: String, val name: String)

@Immutable
@Serializable
data class Defaults(val output: String? = null, val input: String? = null)

@Immutable
@Serializable
data class App(
    val id: String,
    val name: String,
    val volume: Float,
    val muted: Boolean,
    val active: Boolean,
    /** The device this app is pinned to. Null follows the default. */
    val route: String? = null,
    val iconRev: String? = null,
) {
    val level get() = Level(volume, muted)
}

/** Something on the PC that plays music or video. */
@Immutable
@Serializable
data class Player(
    val id: String,
    /** The program, such as "Spotify". */
    val name: String,
    /** Empty if the program does not say. */
    val title: String = "",
    val artist: String = "",
    val playing: Boolean = false,
    val canPlayPause: Boolean = false,
    val canNext: Boolean = false,
    val canPrevious: Boolean = false,
    /** The ID of the cover picture. */
    val art: String? = null,
)

/**
 * The player to show: the one picked on the tablet while it exists, else one
 * that is playing, else the one Windows would control.
 */
fun List<Player>.shown(picked: String?): Player? =
    find { it.id == picked } ?: find { it.playing } ?: firstOrNull()

/** Everything the mixer screen shows, apart from the meters. */
@Immutable
data class Mixer(
    val serverName: String,
    val clientId: String,
    val seq: Long,
    val master: Level?,
    val mic: Level?,
    val defaults: Defaults,
    val devices: List<Device>,
    val apps: List<App>,
    /** False if the PC runs a version that cannot bring apps to the front. */
    val showApps: Boolean = false,
) {
    val outputs get() = devices.filter { it.isOutput }
    val inputs get() = devices.filter { !it.isOutput }

    /** Null if the change skips ahead, which means something was missed. */
    fun apply(event: ServerMessage.Changed): Mixer? = when {
        event.seq <= seq -> this
        event.seq != seq + 1 -> null
        else -> event.change.applyTo(this).copy(seq = event.seq)
    }
}

/** One step from one mixer state to the next. */
sealed interface Change {
    fun applyTo(mixer: Mixer): Mixer

    data class Master(val volume: Float?, val muted: Boolean?) : Change {
        override fun applyTo(mixer: Mixer) = mixer.copy(master = mixer.master.with(volume, muted))
    }

    data class Mic(val volume: Float?, val muted: Boolean?) : Change {
        override fun applyTo(mixer: Mixer) = mixer.copy(mic = mixer.mic.with(volume, muted))
    }

    data class Devices(val devices: List<Device>, val defaults: Defaults) : Change {
        // The server says nothing else when a device disappears.
        override fun applyTo(mixer: Mixer) = mixer.copy(
            devices = devices,
            defaults = defaults,
            master = mixer.master.takeIf { defaults.output != null },
            mic = mixer.mic.takeIf { defaults.input != null },
        )
    }

    data class AppAdded(val app: App) : Change {
        // The same order the server uses for a snapshot.
        override fun applyTo(mixer: Mixer) = mixer.copy(
            apps = (mixer.apps.filter { it.id != app.id } + app)
                .sortedWith(compareBy({ it.name.lowercase() }, { it.id })),
        )
    }

    data class AppRemoved(val id: String) : Change {
        override fun applyTo(mixer: Mixer) = mixer.copy(apps = mixer.apps.filter { it.id != id })
    }

    data class AppChanged(
        val id: String,
        val volume: Float?,
        val muted: Boolean?,
        val active: Boolean?,
        val route: Route?,
    ) : Change {
        override fun applyTo(mixer: Mixer) = mixer.copy(
            apps = mixer.apps.map { app ->
                if (app.id != id) return@map app
                app.copy(
                    volume = volume ?: app.volume,
                    muted = muted ?: app.muted,
                    active = active ?: app.active,
                    route = if (route != null) route.deviceId else app.route,
                )
            },
        )
    }

    /** Tells "now follows the default" (null inside) from "not mentioned". */
    data class Route(val deviceId: String?)

    /** A change type this version does not know. Only its number matters. */
    data object Unknown : Change {
        override fun applyTo(mixer: Mixer) = mixer
    }
}

private fun Level?.with(volume: Float?, muted: Boolean?) =
    Level(volume ?: this?.volume ?: 0f, muted ?: this?.muted ?: false)
