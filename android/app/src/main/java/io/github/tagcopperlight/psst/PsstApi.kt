package io.github.tagcopperlight.psst

import org.json.JSONObject
import java.io.BufferedReader
import java.io.InputStreamReader
import java.net.HttpURLConnection
import java.net.URI
import java.net.URL

object PsstApi {
    private const val CONNECT_TIMEOUT_MS = 10_000
    private const val READ_TIMEOUT_MS = 15_000

    sealed class SessionState {
        data class Valid(val acts: Boolean, val vapid: String) : SessionState()
        data object Invalid : SessionState()
        data class Error(val message: String) : SessionState()
    }

    data class PairStartResult(
        val code: String,
        val pairingCookie: String,
    )

    sealed class PollResult {
        data object Waiting : PollResult()
        data object Approved : PollResult()
        data object Expired : PollResult()
        data class Error(val message: String) : PollResult()
    }

    data class PairTokens(
        val deviceId: String,
        val sessionToken: String,
        val acts: Boolean,
        val vapid: String,
    )

    fun normalizeUrl(raw: String): String? {
        val trimmed = raw.trim().trimEnd('/')
        if (trimmed.isEmpty()) return null
        val withScheme = if (trimmed.startsWith("http://") || trimmed.startsWith("https://")) {
            trimmed
        } else {
            "https://$trimmed"
        }
        return try {
            val uri = URI(withScheme)
            if (uri.scheme != "http" && uri.scheme != "https") return null
            if (uri.host.isNullOrBlank()) return null
            withScheme
        } catch (_: Exception) {
            null
        }
    }

    fun checkSession(baseUrl: String, sessionToken: String): SessionState {
        return try {
            val conn = open("$baseUrl/api/me", "GET")
            conn.setRequestProperty("Authorization", "Bearer $sessionToken")
            val code = conn.responseCode
            val body = readBody(conn)
            conn.disconnect()
            when (code) {
                200 -> {
                    val json = JSONObject(body)
                    val device = json.getJSONObject("device")
                    val acts = device.optBoolean("acts", false)
                    val vapid = json.optString("vapid", "")
                    SessionState.Valid(acts = acts, vapid = vapid)
                }
                401 -> SessionState.Invalid
                else -> SessionState.Error(errorMessage(body, code))
            }
        } catch (e: Exception) {
            SessionState.Error(e.message ?: "Network error")
        }
    }

    fun startPairing(baseUrl: String, hint: String): Result<PairStartResult> {
        return try {
            val conn = open("$baseUrl/api/pair", "POST")
            conn.doOutput = true
            conn.setRequestProperty("Content-Type", "application/json")
            val payload = JSONObject().put("hint", hint).toString().toByteArray(Charsets.UTF_8)
            conn.outputStream.use { it.write(payload) }

            val code = conn.responseCode
            val body = readBody(conn)
            val cookie = extractCookie(conn, "psst_pairing")
            conn.disconnect()

            if (code != 200) {
                return Result.failure(IllegalStateException(errorMessage(body, code)))
            }
            if (cookie == null) {
                return Result.failure(IllegalStateException("Missing pairing cookie"))
            }
            val json = JSONObject(body)
            Result.success(
                PairStartResult(
                    code = json.getString("code"),
                    pairingCookie = cookie,
                )
            )
        } catch (e: Exception) {
            Result.failure(e)
        }
    }

    fun pollPairing(baseUrl: String, pairingCookie: String): PollResult {
        return try {
            val conn = open("$baseUrl/api/pair", "GET")
            conn.setRequestProperty("Cookie", pairingCookie)
            val code = conn.responseCode
            val body = readBody(conn)
            conn.disconnect()
            when (code) {
                200 -> {
                    val json = JSONObject(body)
                    if (json.optBoolean("approved", false)) PollResult.Approved else PollResult.Waiting
                }
                404 -> PollResult.Expired
                else -> PollResult.Error(errorMessage(body, code))
            }
        } catch (e: Exception) {
            PollResult.Error(e.message ?: "Network error")
        }
    }

    fun completePairing(baseUrl: String, pairingCookie: String): Result<PairTokens> {
        return try {
            val conn = open("$baseUrl/api/pair/complete", "POST")
            conn.doOutput = true
            conn.setRequestProperty("Cookie", pairingCookie)
            conn.outputStream.use { }

            val code = conn.responseCode
            val body = readBody(conn)
            conn.disconnect()

            if (code != 200) {
                return Result.failure(IllegalStateException(errorMessage(body, code)))
            }
            val json = JSONObject(body)
            val device = json.getJSONObject("device")
            Result.success(
                PairTokens(
                    deviceId = json.getString("device_id"),
                    sessionToken = json.getString("session_token"),
                    acts = device.optBoolean("acts", false),
                    vapid = json.optString("vapid", ""),
                )
            )
        } catch (e: Exception) {
            Result.failure(e)
        }
    }

    fun subscribePush(
        baseUrl: String,
        sessionToken: String,
        endpoint: String,
        p256dh: String,
        auth: String,
    ): Result<Unit> {
        return try {
            val conn = open("$baseUrl/api/push", "PUT")
            conn.doOutput = true
            conn.setRequestProperty("Authorization", "Bearer $sessionToken")
            conn.setRequestProperty("Content-Type", "application/json")
            val keys = JSONObject()
                .put("p256dh", p256dh)
                .put("auth", auth)
            val subscription = JSONObject()
                .put("endpoint", endpoint)
                .put("keys", keys)
            val payload = JSONObject()
                .put("subscription", subscription)
                .toString()
                .toByteArray(Charsets.UTF_8)
            conn.outputStream.use { it.write(payload) }

            val code = conn.responseCode
            val body = readBody(conn)
            conn.disconnect()

            if (code in 200..299) {
                Result.success(Unit)
            } else {
                Result.failure(IllegalStateException(errorMessage(body, code)))
            }
        } catch (e: Exception) {
            Result.failure(e)
        }
    }

    fun unsubscribePush(baseUrl: String, sessionToken: String): Result<Unit> {
        return try {
            val conn = open("$baseUrl/api/push", "DELETE")
            conn.setRequestProperty("Authorization", "Bearer $sessionToken")
            val code = conn.responseCode
            val body = readBody(conn)
            conn.disconnect()
            if (code in 200..299 || code == 401) {
                Result.success(Unit)
            } else {
                Result.failure(IllegalStateException(errorMessage(body, code)))
            }
        } catch (e: Exception) {
            Result.failure(e)
        }
    }

    fun acknowledgeTopic(
        baseUrl: String,
        sessionToken: String,
        source: String,
        key: String,
    ): Result<Unit> {
        return try {
            val conn = open("$baseUrl/api/acknowledge", "POST")
            conn.doOutput = true
            conn.setRequestProperty("Authorization", "Bearer $sessionToken")
            conn.setRequestProperty("Content-Type", "application/json")
            val payload = JSONObject()
                .put("source", source)
                .put("key", key)
                .toString()
                .toByteArray(Charsets.UTF_8)
            conn.outputStream.use { it.write(payload) }

            val code = conn.responseCode
            val body = readBody(conn)
            conn.disconnect()
            if (code in 200..299) {
                Result.success(Unit)
            } else {
                Result.failure(IllegalStateException(errorMessage(body, code)))
            }
        } catch (e: Exception) {
            Result.failure(e)
        }
    }

    private fun open(url: String, method: String): HttpURLConnection {
        val conn = URL(url).openConnection() as HttpURLConnection
        conn.requestMethod = method
        conn.connectTimeout = CONNECT_TIMEOUT_MS
        conn.readTimeout = READ_TIMEOUT_MS
        conn.instanceFollowRedirects = true
        return conn
    }

    private fun readBody(conn: HttpURLConnection): String {
        val stream = if (conn.responseCode in 200..299) conn.inputStream else conn.errorStream
        if (stream == null) return ""
        return BufferedReader(InputStreamReader(stream, Charsets.UTF_8)).use { it.readText() }
    }

    private fun errorMessage(body: String, code: Int): String {
        if (body.isBlank()) return "HTTP $code"
        return try {
            val json = JSONObject(body)
            json.optString("error").ifBlank { body }
        } catch (_: Exception) {
            body
        }
    }

    private fun extractCookie(conn: HttpURLConnection, name: String): String? {
        val headers = conn.headerFields
        for ((key, values) in headers) {
            if (key != null && key.equals("Set-Cookie", ignoreCase = true)) {
                for (raw in values) {
                    val pair = raw.substringBefore(';').trim()
                    if (pair.startsWith("$name=")) {
                        return pair
                    }
                }
            }
        }
        return null
    }
}
