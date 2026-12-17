package io.github.tagcopperlight.psst

import org.unifiedpush.android.connector.FailedReason
import org.unifiedpush.android.connector.PushService
import org.unifiedpush.android.connector.data.PushEndpoint
import org.unifiedpush.android.connector.data.PushMessage

class PsstPushService : PushService() {
    override fun onNewEndpoint(endpoint: PushEndpoint, instance: String) {
        val keys = endpoint.pubKeySet
        PushRegistration.onNewEndpoint(
            context = this,
            url = endpoint.url,
            p256dh = keys?.pubKey,
            auth = keys?.auth,
        )
    }

    override fun onMessage(message: PushMessage, instance: String) {
        val payload = message.content.toString(Charsets.UTF_8)
        NotificationHelper.handlePayload(this, payload)
    }

    override fun onRegistrationFailed(reason: FailedReason, instance: String) {
        PushRegistration.onRegistrationFailed(reason.name)
    }

    override fun onUnregistered(instance: String) {
        PushRegistration.onUnregistered(this)
    }
}
