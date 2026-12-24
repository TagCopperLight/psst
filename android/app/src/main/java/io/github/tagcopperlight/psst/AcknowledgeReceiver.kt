package io.github.tagcopperlight.psst

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import java.util.concurrent.Executors

class AcknowledgeReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != ACTION_ACKNOWLEDGE) return
        val tag = intent.getStringExtra(EXTRA_TAG) ?: return
        val source = intent.getStringExtra(EXTRA_SOURCE) ?: return
        val key = intent.getStringExtra(EXTRA_KEY) ?: return

        val config = ConfigStore(context)
        val baseUrl = config.serverUrl ?: return
        val token = config.sessionToken ?: return
        if (!config.deviceActs) return

        val shown = NotificationHelper.take(context, tag)
        val pendingResult = goAsync()
        executor.execute {
            try {
                val result = PsstApi.acknowledgeTopic(baseUrl, token, source, key)
                if (result.isFailure && shown != null) {
                    NotificationHelper.putBack(context, tag, shown)
                }
            } finally {
                pendingResult.finish()
            }
        }
    }

    companion object {
        const val ACTION_ACKNOWLEDGE = "io.github.tagcopperlight.psst.ACTION_ACKNOWLEDGE"
        const val EXTRA_TAG = "tag"
        const val EXTRA_SOURCE = "source"
        const val EXTRA_KEY = "key"
        private val executor = Executors.newSingleThreadExecutor()
    }
}
