package io.github.tagcopperlight.psst

import android.content.Context
import org.unifiedpush.android.connector.UnifiedPush
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicReference

object PushRegistration {
    private val executor = Executors.newSingleThreadExecutor()
    private val pendingCallback = AtomicReference<((Result<Unit>) -> Unit)?>(null)

    fun enable(context: Context, onComplete: (Result<Unit>) -> Unit) {
        val appContext = context.applicationContext
        val config = ConfigStore(appContext)
        val vapid = config.vapidKey?.takeIf { it.isNotBlank() }
        if (config.serverUrl.isNullOrBlank() || config.sessionToken.isNullOrBlank()) {
            onComplete(Result.failure(IllegalStateException("Not signed in.")))
            return
        }

        val distributors = UnifiedPush.getDistributors(appContext)
        if (distributors.isEmpty()) {
            onComplete(
                Result.failure(
                    IllegalStateException("No UnifiedPush distributor installed (e.g. ntfy or Sunup).")
                )
            )
            return
        }

        val chosen = UnifiedPush.getSavedDistributor(appContext)
            ?.takeIf { distributors.contains(it) }
            ?: distributors.first()

        UnifiedPush.saveDistributor(appContext, chosen)
        pendingCallback.set(onComplete)
        UnifiedPush.register(
            context = appContext,
            messageForDistributor = "psst notifications",
            vapid = vapid,
        )
    }

    fun disable(context: Context, onComplete: (Result<Unit>) -> Unit) {
        val appContext = context.applicationContext
        val config = ConfigStore(appContext)
        val baseUrl = config.serverUrl
        val token = config.sessionToken

        pendingCallback.set(null)
        UnifiedPush.unregister(appContext)
        config.notificationsEnabled = false
        config.pushEndpoint = null

        if (baseUrl.isNullOrBlank() || token.isNullOrBlank()) {
            onComplete(Result.success(Unit))
            return
        }

        executor.execute {
            val result = PsstApi.unsubscribePush(baseUrl, token)
            onComplete(result)
        }
    }

    fun onNewEndpoint(context: Context, url: String, p256dh: String?, auth: String?) {
        val appContext = context.applicationContext
        val config = ConfigStore(appContext)
        val baseUrl = config.serverUrl
        val token = config.sessionToken
        if (baseUrl.isNullOrBlank() || token.isNullOrBlank()) {
            finishPending(Result.failure(IllegalStateException("Not signed in.")))
            return
        }
        if (p256dh.isNullOrBlank() || auth.isNullOrBlank()) {
            finishPending(
                Result.failure(
                    IllegalStateException("UnifiedPush distributor did not provide Web Push encryption keys.")
                )
            )
            return
        }

        executor.execute {
            val result = PsstApi.subscribePush(baseUrl, token, url, p256dh, auth)
            if (result.isSuccess) {
                config.notificationsEnabled = true
                config.pushEndpoint = url
            }
            finishPending(result)
        }
    }

    fun onRegistrationFailed(reason: String) {
        finishPending(Result.failure(IllegalStateException("Push registration failed: $reason")))
    }

    fun onUnregistered(context: Context) {
        val appContext = context.applicationContext
        val config = ConfigStore(appContext)
        config.notificationsEnabled = false
        config.pushEndpoint = null
        val baseUrl = config.serverUrl ?: return
        val token = config.sessionToken ?: return
        executor.execute {
            PsstApi.unsubscribePush(baseUrl, token)
        }
    }

    private fun finishPending(result: Result<Unit>) {
        pendingCallback.getAndSet(null)?.invoke(result)
    }
}
