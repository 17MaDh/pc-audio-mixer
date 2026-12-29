package com.pcaudiomixer.data

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.floatOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put

/** The messages described in docs/protocol.md. */
const val PROTOCOL_VERSION = 1

private val json = Json { ignoreUnknownKeys = true }

class Peaks(val master: Float, val mic: Float, val apps: Map<String, Float>)

sealed interface ServerMessage {
    data class Snapshot(val mixer: Mixer) : ServerMessage
    data class Changed(val seq: Long, val change: Change) : ServerMessage
    class PeakLevels(val peaks: Peaks) : ServerMessage
    data class Media(val players: List<Player>) : ServerMessage
    data class Ack(val req: Long) : ServerMessage
    data class Error(val req: Long?, val code: String, val message: String) : ServerMessage

    companion object {
        /** Throws IllegalArgumentException for anything that is not a message. */
        fun parse(text: String): ServerMessage {
            val body = json.parseToJsonElement(text).jsonObject
            return when (val type = body.string("type")) {
                "snapshot" -> Snapshot(
                    Mixer(
                        serverName = body.string("serverName").orEmpty(),
                        clientId = body.string("clientId").orEmpty(),
                        seq = requireNotNull(body.long("seq")) { "snapshot without seq" },
                        master = body.decode("master"),
                        mic = body.decode("mic"),
                        defaults = body.decode("defaults") ?: Defaults(),
                        devices = body.decode<List<Device>>("devices").orEmpty(),
                        apps = body.decode<List<App>>("apps").orEmpty(),
                        showApps = body.boolean("showApps") ?: false,
                    ),
                )
                "peaks" -> PeakLevels(
                    Peaks(
                        master = body.float("master") ?: 0f,
                        mic = body.float("mic") ?: 0f,
                        apps = body["apps"]?.jsonObject.orEmpty().mapValues { it.value.jsonPrimitive.floatOrNull ?: 0f },
                    ),
                )
                "media" -> Media(body.decode<List<Player>>("players").orEmpty())
                "ack" -> Ack(requireNotNull(body.long("req")) { "ack without req" })
                "error" -> Error(body.long("req"), body.string("code").orEmpty(), body.string("message").orEmpty())
                else -> Changed(requireNotNull(body.long("seq")) { "unknown message $type" }, change(type, body))
            }
        }

        private fun change(type: String?, body: JsonObject): Change {
            fun id() = requireNotNull(body.string("id")) { "$type without id" }
            return when (type) {
                "masterChanged" -> Change.Master(body.float("volume"), body.boolean("muted"))
                "micChanged" -> Change.Mic(body.float("volume"), body.boolean("muted"))
                "devicesChanged" -> Change.Devices(
                    body.decode<List<Device>>("devices").orEmpty(),
                    body.decode("defaults") ?: Defaults(),
                )
                "appAdded" -> Change.AppAdded(requireNotNull(body.decode("app")) { "appAdded without app" })
                "appRemoved" -> Change.AppRemoved(id())
                "appChanged" -> Change.AppChanged(
                    id = id(),
                    volume = body.float("volume"),
                    muted = body.boolean("muted"),
                    active = body.boolean("active"),
                    route = if ("route" in body) Change.Route(body.string("route")) else null,
                )
                else -> Change.Unknown
            }
        }
    }
}

/** What a fader or mute button belongs to. */
sealed interface Target {
    data object Master : Target
    data object Mic : Target
    data class AppStrip(val id: String) : Target
}

enum class MediaAction { Play, Pause, Next, Previous }

sealed interface Command {
    data class SetLevel(val target: Target, val volume: Float? = null, val muted: Boolean? = null) : Command
    data class RouteApp(val id: String, val deviceId: String?) : Command
    data class SetDefaultDevice(val device: Device) : Command
    data class SetSpatialSound(val deviceId: String, val format: String?) : Command
    data class ShowApp(val id: String) : Command
    data class Media(val player: String, val action: MediaAction) : Command

    fun toJson(req: Long): String = buildJsonObject {
        put("req", req)
        when (this@Command) {
            is SetLevel -> {
                when (target) {
                    Target.Master -> put("type", "setMaster")
                    Target.Mic -> put("type", "setMic")
                    is Target.AppStrip -> {
                        put("type", "setApp")
                        put("id", target.id)
                    }
                }
                volume?.let { put("volume", it) }
                muted?.let { put("muted", it) }
            }
            is RouteApp -> {
                put("type", "routeApp")
                put("id", id)
                put("deviceId", deviceId)
            }
            is SetDefaultDevice -> {
                put("type", "setDefaultDevice")
                put("flow", device.flow)
                put("deviceId", device.id)
            }
            is SetSpatialSound -> {
                put("type", "setSpatialSound")
                put("deviceId", deviceId)
                put("format", format)
            }
            is ShowApp -> {
                put("type", "showApp")
                put("id", id)
            }
            is Media -> {
                put("type", "media")
                put("player", player)
                put("action", action.name.lowercase())
            }
        }
    }.toString()
}

object ClientMessage {
    fun hello(clientName: String) = buildJsonObject {
        put("type", "hello")
        put("protocol", PROTOCOL_VERSION)
        put("clientName", clientName)
    }.toString()

    fun setMeters(enabled: Boolean) = buildJsonObject {
        put("type", "setMeters")
        put("enabled", enabled)
    }.toString()

    const val RESYNC = """{"type":"resync"}"""
}

private fun JsonObject.primitive(key: String) = get(key)?.jsonPrimitive
private fun JsonObject.string(key: String) = primitive(key)?.contentOrNull
private fun JsonObject.long(key: String) = primitive(key)?.longOrNull
private fun JsonObject.float(key: String) = primitive(key)?.floatOrNull
private fun JsonObject.boolean(key: String) = primitive(key)?.booleanOrNull

private inline fun <reified T> JsonObject.decode(key: String): T? {
    val element: JsonElement = get(key) ?: return null
    return json.decodeFromJsonElement<T?>(element)
}
