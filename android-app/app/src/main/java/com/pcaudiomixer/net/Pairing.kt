package com.pcaudiomixer.net

import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import okhttp3.HttpUrl
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody

sealed interface PairResult {
    data class Paired(val pc: PairedPc) : PairResult
    data object WrongCode : PairResult

    /** The code expired, was used, or the PC's window is closed. */
    data object Closed : PairResult
    data object Unreachable : PairResult
    data object BadAddress : PairResult
}


suspend fun OkHttpClient.pair(host: String, port: Int, code: String, clientName: String): PairResult =
    withContext(Dispatchers.IO) {
        val url = try {
            HttpUrl.Builder().scheme("http").host(host).port(port).addPathSegment("pair").build()
        } catch (_: IllegalArgumentException) {
            return@withContext PairResult.BadAddress
        }
        val body = buildJsonObject {
            put("code", code)
            put("clientName", clientName)
        }
        val request = Request.Builder().url(url)
            .post(body.toString().toRequestBody("application/json".toMediaType())).build()
        try {
            newCall(request).execute().use { response ->
                val answer = Json.parseToJsonElement(response.body.string()).jsonObject
                when {
                    response.isSuccessful -> PairResult.Paired(
                        PairedPc(answer.text("serverId"), answer.text("serverName"), host, port, answer.text("token")),
                    )
                    answer["code"]?.jsonPrimitive?.content == "WRONG_CODE" -> PairResult.WrongCode
                    else -> PairResult.Closed
                }
            }
        } catch (_: IOException) {
            PairResult.Unreachable
        } catch (_: IllegalArgumentException) {
            // Something answered, but it is not the mixer.
            PairResult.Unreachable
        }
    }

private fun JsonObject.text(key: String) =
    requireNotNull(get(key)) { "missing $key" }.jsonPrimitive.content
