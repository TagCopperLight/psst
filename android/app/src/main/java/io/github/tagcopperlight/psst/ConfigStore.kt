package io.github.tagcopperlight.psst

import android.content.Context

class ConfigStore(context: Context) {
    private val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    var serverUrl: String?
        get() = prefs.getString(KEY_SERVER_URL, null)
        set(value) {
            prefs.edit().apply {
                if (value == null) remove(KEY_SERVER_URL) else putString(KEY_SERVER_URL, value)
            }.apply()
        }

    var deviceId: String?
        get() = prefs.getString(KEY_DEVICE_ID, null)
        set(value) {
            prefs.edit().apply {
                if (value == null) remove(KEY_DEVICE_ID) else putString(KEY_DEVICE_ID, value)
            }.apply()
        }

    var sessionToken: String?
        get() = prefs.getString(KEY_SESSION_TOKEN, null)
        set(value) {
            prefs.edit().apply {
                if (value == null) remove(KEY_SESSION_TOKEN) else putString(KEY_SESSION_TOKEN, value)
            }.apply()
        }

    var deviceActs: Boolean
        get() = prefs.getBoolean(KEY_DEVICE_ACTS, false)
        set(value) {
            prefs.edit().putBoolean(KEY_DEVICE_ACTS, value).apply()
        }

    var vapidKey: String?
        get() = prefs.getString(KEY_VAPID_KEY, null)
        set(value) {
            prefs.edit().apply {
                if (value == null) remove(KEY_VAPID_KEY) else putString(KEY_VAPID_KEY, value)
            }.apply()
        }

    var notificationsEnabled: Boolean
        get() = prefs.getBoolean(KEY_NOTIFICATIONS_ENABLED, false)
        set(value) {
            prefs.edit().putBoolean(KEY_NOTIFICATIONS_ENABLED, value).apply()
        }

    var pushEndpoint: String?
        get() = prefs.getString(KEY_PUSH_ENDPOINT, null)
        set(value) {
            prefs.edit().apply {
                if (value == null) remove(KEY_PUSH_ENDPOINT) else putString(KEY_PUSH_ENDPOINT, value)
            }.apply()
        }

    fun saveSession(url: String, deviceId: String, sessionToken: String, acts: Boolean, vapid: String) {
        prefs.edit()
            .putString(KEY_SERVER_URL, url)
            .putString(KEY_DEVICE_ID, deviceId)
            .putString(KEY_SESSION_TOKEN, sessionToken)
            .putBoolean(KEY_DEVICE_ACTS, acts)
            .putString(KEY_VAPID_KEY, vapid)
            .apply()
    }

    fun clearSession() {
        prefs.edit()
            .remove(KEY_DEVICE_ID)
            .remove(KEY_SESSION_TOKEN)
            .remove(KEY_DEVICE_ACTS)
            .remove(KEY_VAPID_KEY)
            .remove(KEY_NOTIFICATIONS_ENABLED)
            .remove(KEY_PUSH_ENDPOINT)
            .apply()
    }

    companion object {
        private const val PREFS_NAME = "psst_config"
        private const val KEY_SERVER_URL = "server_url"
        private const val KEY_DEVICE_ID = "device_id"
        private const val KEY_SESSION_TOKEN = "session_token"
        private const val KEY_DEVICE_ACTS = "device_acts"
        private const val KEY_VAPID_KEY = "vapid_key"
        private const val KEY_NOTIFICATIONS_ENABLED = "notifications_enabled"
        private const val KEY_PUSH_ENDPOINT = "push_endpoint"
    }
}
