package io.github.tagcopperlight.psst

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import org.json.JSONObject

object NotificationHelper {
    const val CHANNEL_QUESTION = "psst_question"
    const val CHANNEL_ERROR = "psst_error"
    const val CHANNEL_WARN = "psst_warn"
    const val CHANNEL_INFO = "psst_info"
    const val NOTIFICATION_ID = 0

    fun ensureChannels(context: Context) {
        val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        val channels = listOf(
            NotificationChannel(
                CHANNEL_QUESTION,
                context.getString(R.string.channel_question_name),
                NotificationManager.IMPORTANCE_HIGH,
            ).apply {
                description = context.getString(R.string.channel_question_desc)
            },
            NotificationChannel(
                CHANNEL_ERROR,
                context.getString(R.string.channel_error_name),
                NotificationManager.IMPORTANCE_HIGH,
            ).apply {
                description = context.getString(R.string.channel_error_desc)
            },
            NotificationChannel(
                CHANNEL_WARN,
                context.getString(R.string.channel_warn_name),
                NotificationManager.IMPORTANCE_DEFAULT,
            ).apply {
                description = context.getString(R.string.channel_warn_desc)
            },
            NotificationChannel(
                CHANNEL_INFO,
                context.getString(R.string.channel_info_name),
                NotificationManager.IMPORTANCE_LOW,
            ).apply {
                description = context.getString(R.string.channel_info_desc)
            },
        )
        manager.createNotificationChannels(channels)
    }

    fun handlePayload(context: Context, raw: String) {
        val json = try {
            JSONObject(raw)
        } catch (_: Exception) {
            return
        }
        val kind = json.optString("kind")
        val tag = json.optString("tag").ifBlank { return }
        val manager = NotificationManagerCompat.from(context)

        if (kind == "close") {
            manager.cancel(tag, NOTIFICATION_ID)
            return
        }
        if (kind != "show") return

        ensureChannels(context)

        val title = json.optString("title", context.getString(R.string.app_name))
        val body = json.optString("body", "")
        val url = json.optString("url", "/")
        val category = json.optString("category", "")
        val channelId = channelFor(category, title)

        val openIntent = Intent(context, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            putExtra(MainActivity.EXTRA_PATH, url)
        }
        val openPending = PendingIntent.getActivity(
            context,
            tag.hashCode(),
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        val builder = NotificationCompat.Builder(context, channelId)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setContentIntent(openPending)
            .setAutoCancel(true)
            .setOnlyAlertOnce(false)

        val config = ConfigStore(context)
        val topicPair = extractTopic(json, url)
        if (config.deviceActs && topicPair != null && channelId != CHANNEL_QUESTION) {
            val (source, key) = topicPair
            val ackIntent = Intent(context, AcknowledgeReceiver::class.java).apply {
                action = AcknowledgeReceiver.ACTION_ACKNOWLEDGE
                putExtra(AcknowledgeReceiver.EXTRA_TAG, tag)
                putExtra(AcknowledgeReceiver.EXTRA_SOURCE, source)
                putExtra(AcknowledgeReceiver.EXTRA_KEY, key)
            }
            val ackPending = PendingIntent.getBroadcast(
                context,
                (tag + ":ack").hashCode(),
                ackIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            builder.addAction(0, context.getString(R.string.action_acknowledge), ackPending)
        }

        post(manager, tag, builder.build())
    }

    fun take(context: Context, tag: String): Notification? {
        val manager = NotificationManagerCompat.from(context)
        val shown = manager.activeNotifications.find { it.tag == tag }?.notification
        manager.cancel(tag, NOTIFICATION_ID)
        return shown
    }

    fun putBack(context: Context, tag: String, notification: Notification) =
        post(NotificationManagerCompat.from(context), tag, notification)

    private fun post(manager: NotificationManagerCompat, tag: String, notification: Notification) {
        try {
            manager.notify(tag, NOTIFICATION_ID, notification)
        } catch (_: SecurityException) {
        }
    }

    private fun channelFor(category: String, title: String): String {
        return when (category.lowercase()) {
            "question" -> CHANNEL_QUESTION
            "error" -> CHANNEL_ERROR
            "warn" -> CHANNEL_WARN
            "info", "debug" -> CHANNEL_INFO
            else -> when {
                title.startsWith("Question") -> CHANNEL_QUESTION
                title.startsWith("Error") -> CHANNEL_ERROR
                title.startsWith("Warn") -> CHANNEL_WARN
                else -> CHANNEL_INFO
            }
        }
    }

    private fun extractTopic(json: JSONObject, url: String): Pair<String, String>? {
        val source = json.optString("source", "")
        val key = json.optString("key", "")
        if (source.isNotBlank() && key.isNotBlank()) {
            return source to key
        }
        if (url.startsWith("/topic/")) {
            val rest = url.removePrefix("/topic/")
            val slash = rest.indexOf('/')
            if (slash > 0 && slash < rest.length - 1) {
                val decodedSource = Uri.decode(rest.substring(0, slash))
                val decodedKey = Uri.decode(rest.substring(slash + 1))
                if (decodedSource.isNotBlank() && decodedKey.isNotBlank()) {
                    return decodedSource to decodedKey
                }
            }
        }
        return null
    }
}
