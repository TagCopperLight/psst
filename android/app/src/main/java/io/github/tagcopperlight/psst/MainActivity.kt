package io.github.tagcopperlight.psst

import android.Manifest
import android.annotation.SuppressLint
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.View
import android.view.inputmethod.EditorInfo
import android.webkit.CookieManager
import android.webkit.JavascriptInterface
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.TextView
import androidx.activity.OnBackPressedCallback
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import org.json.JSONObject
import java.util.concurrent.Executors

class MainActivity : AppCompatActivity() {
    private lateinit var config: ConfigStore
    private lateinit var rootContainer: FrameLayout
    private lateinit var webView: WebView
    private lateinit var setupContainer: ScrollView
    private lateinit var urlForm: LinearLayout
    private lateinit var urlInput: EditText
    private lateinit var connectButton: Button
    private lateinit var codeCard: LinearLayout
    private lateinit var codeText: TextView
    private lateinit var cancelPairButton: Button
    private lateinit var setupError: TextView
    private lateinit var errorOverlay: LinearLayout
    private lateinit var errorDetail: TextView
    private lateinit var retryButton: Button
    private lateinit var changeServerButton: Button
    private lateinit var loadingOverlay: FrameLayout
    private lateinit var loadingSpinner: ProgressBar

    private val executor = Executors.newSingleThreadExecutor()
    private val mainHandler = Handler(Looper.getMainLooper())

    private var activePairingUrl: String? = null
    private var activePairingCookie: String? = null
    private var pollRunnable: Runnable? = null
    private var pendingPath: String? = null
    private var pendingNotificationCallbackId: Int? = null
    private var pendingAutoRegister = false
    private var pageFailed = false

    private val notificationPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted ->
        val callbackId = pendingNotificationCallbackId
        pendingNotificationCallbackId = null
        val autoRegister = pendingAutoRegister
        pendingAutoRegister = false

        if (granted) {
            PushRegistration.enable(this) { result ->
                if (callbackId != null) {
                    deliverBridgeCallback(callbackId, result)
                }
            }
        } else if (callbackId != null) {
            deliverBridgeCallback(
                callbackId,
                Result.failure(IllegalStateException("Notifications are blocked in Android settings.")),
            )
        } else if (autoRegister) {
            config.notificationsEnabled = false
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        config = ConfigStore(this)
        NotificationHelper.ensureChannels(this)
        bindViews()
        applyWindowInsets()
        configureWebView()
        configureListeners()
        configureBackNavigation()

        pendingPath = extractTargetPath(intent)
        bootstrap()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        val path = extractTargetPath(intent) ?: return
        val baseUrl = config.serverUrl ?: return
        if (webView.visibility == View.VISIBLE) {
            showPath(baseUrl, path)
        } else {
            pendingPath = path
        }
    }

    override fun onDestroy() {
        stopPolling()
        executor.shutdownNow()
        webView.destroy()
        super.onDestroy()
    }

    private fun bindViews() {
        rootContainer = findViewById(R.id.rootContainer)
        webView = findViewById(R.id.webView)
        setupContainer = findViewById(R.id.setupContainer)
        urlForm = findViewById(R.id.urlForm)
        urlInput = findViewById(R.id.urlInput)
        connectButton = findViewById(R.id.connectButton)
        codeCard = findViewById(R.id.codeCard)
        codeText = findViewById(R.id.codeText)
        cancelPairButton = findViewById(R.id.cancelPairButton)
        setupError = findViewById(R.id.setupError)
        errorOverlay = findViewById(R.id.errorOverlay)
        errorDetail = findViewById(R.id.errorDetail)
        retryButton = findViewById(R.id.retryButton)
        changeServerButton = findViewById(R.id.changeServerButton)
        loadingOverlay = findViewById(R.id.loadingOverlay)
        loadingSpinner = findViewById(R.id.loadingSpinner)
    }

    private fun applyWindowInsets() {
        ViewCompat.setOnApplyWindowInsetsListener(rootContainer) { view, insets ->
            val bars = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() or
                    WindowInsetsCompat.Type.displayCutout() or
                    WindowInsetsCompat.Type.ime(),
            )
            view.setPadding(bars.left, bars.top, bars.right, bars.bottom)
            WindowInsetsCompat.CONSUMED
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun configureWebView() {
        webView.setBackgroundColor(Color.parseColor("#131217"))
        webView.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            cacheMode = WebSettings.LOAD_DEFAULT
            setSupportMultipleWindows(false)
        }
        webView.addJavascriptInterface(AndroidBridge(), "psstAndroid")
        webView.webChromeClient = WebChromeClient()
        webView.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(
                view: WebView,
                request: WebResourceRequest,
            ): Boolean {
                val target = request.url ?: return false
                val baseUrl = config.serverUrl ?: return false
                if (isSameOrigin(baseUrl, target)) {
                    return false
                }
                if (target.scheme == "http" || target.scheme == "https") {
                    startActivity(Intent(Intent.ACTION_VIEW, target))
                    return true
                }
                return false
            }

            override fun onReceivedError(
                view: WebView,
                request: WebResourceRequest,
                error: WebResourceError,
            ) {
                if (request.isForMainFrame) {
                    failPage(error.description?.toString() ?: getString(R.string.error_unreachable))
                }
            }

            override fun onReceivedHttpError(
                view: WebView,
                request: WebResourceRequest,
                response: WebResourceResponse,
            ) {
                if (request.isForMainFrame) {
                    failPage(getString(R.string.error_http, response.statusCode))
                }
            }

            override fun onPageCommitVisible(view: WebView, url: String) {
                if (!pageFailed) loadingOverlay.visibility = View.GONE
            }

            override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
                rootContainer.removeView(view)
                recreate()
                return true
            }
        }
    }

    private fun configureListeners() {
        connectButton.setOnClickListener { startEnrollment() }
        urlInput.setOnEditorActionListener { _, actionId, _ ->
            if (actionId == EditorInfo.IME_ACTION_GO || actionId == EditorInfo.IME_ACTION_DONE) {
                startEnrollment()
                true
            } else {
                false
            }
        }
        cancelPairButton.setOnClickListener {
            stopPolling()
            showSetup(errorMessage = null)
        }
        retryButton.setOnClickListener { bootstrap() }
        changeServerButton.setOnClickListener {
            stopPolling()
            PushRegistration.disable(this) {}
            config.clearSession()
            clearWebCookies()
            showSetup(errorMessage = null)
        }
    }

    private fun configureBackNavigation() {
        onBackPressedDispatcher.addCallback(
            this,
            object : OnBackPressedCallback(true) {
                override fun handleOnBackPressed() {
                    if (webView.visibility == View.VISIBLE && webView.canGoBack()) {
                        webView.goBack()
                    } else {
                        moveTaskToBack(true)
                    }
                }
            },
        )
    }

    private fun bootstrap() {
        val url = config.serverUrl
        val session = config.sessionToken
        if (url.isNullOrBlank() || session.isNullOrBlank()) {
            showSetup(errorMessage = null)
            return
        }

        openWebApp(url)
        checkSession(url, session)
    }

    private fun checkSession(url: String, session: String) {
        executor.execute {
            val state = PsstApi.checkSession(url, session)
            mainHandler.post {
                if (isDestroyed || config.sessionToken != session) return@post
                when (state) {
                    is PsstApi.SessionState.Valid -> {
                        config.deviceActs = state.acts
                        if (state.vapid.isNotBlank()) {
                            config.vapidKey = state.vapid
                        }
                    }
                    is PsstApi.SessionState.Invalid -> {
                        PushRegistration.disable(this) {}
                        config.clearSession()
                        clearWebCookies()
                        webView.loadUrl("about:blank")
                        showSetup(getString(R.string.error_session_revoked))
                    }
                    is PsstApi.SessionState.Error -> {}
                }
            }
        }
    }

    private fun startEnrollment() {
        val normalized = PsstApi.normalizeUrl(urlInput.text.toString())
        if (normalized == null) {
            showSetupError(getString(R.string.error_invalid_url))
            return
        }

        stopPolling()
        hideSetupError()
        connectButton.isEnabled = false
        connectButton.text = getString(R.string.connecting)

        val hint = "Android (${Build.MODEL})"
        executor.execute {
            val result = PsstApi.startPairing(normalized, hint)
            mainHandler.post {
                if (isDestroyed) return@post
                connectButton.isEnabled = true
                connectButton.text = getString(R.string.connect)
                result.fold(
                    onSuccess = { started ->
                        activePairingUrl = normalized
                        activePairingCookie = started.pairingCookie
                        config.serverUrl = normalized
                        showCodeCard(started.code)
                        schedulePoll()
                    },
                    onFailure = { err ->
                        showSetupError(err.message ?: getString(R.string.error_unreachable))
                    },
                )
            }
        }
    }

    private fun schedulePoll() {
        val runnable = Runnable {
            val url = activePairingUrl ?: return@Runnable
            val cookie = activePairingCookie ?: return@Runnable
            executor.execute {
                val poll = PsstApi.pollPairing(url, cookie)
                mainHandler.post {
                    if (isDestroyed || activePairingCookie != cookie) return@post
                    when (poll) {
                        is PsstApi.PollResult.Waiting -> schedulePoll()
                        is PsstApi.PollResult.Approved -> finishEnrollment(url, cookie)
                        is PsstApi.PollResult.Expired -> {
                            stopPolling()
                            showSetup(getString(R.string.error_pairing_expired))
                        }
                        is PsstApi.PollResult.Error -> schedulePoll()
                    }
                }
            }
        }
        pollRunnable = runnable
        mainHandler.postDelayed(runnable, POLL_INTERVAL_MS)
    }

    private fun finishEnrollment(url: String, cookie: String) {
        stopPolling()
        executor.execute {
            val result = PsstApi.completePairing(url, cookie)
            mainHandler.post {
                if (isDestroyed) return@post
                result.fold(
                    onSuccess = { tokens ->
                        config.saveSession(
                            url = url,
                            deviceId = tokens.deviceId,
                            sessionToken = tokens.sessionToken,
                            acts = tokens.acts,
                            vapid = tokens.vapid,
                        )
                        openWebApp(url)
                        requestNotificationsOnEnrollment()
                    },
                    onFailure = { err ->
                        showSetup(err.message ?: getString(R.string.error_unreachable))
                    },
                )
            }
        }
    }

    private fun requestNotificationsOnEnrollment() {
        if (hasNotificationPermission()) {
            PushRegistration.enable(this) {}
        } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            pendingAutoRegister = true
            notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }

    private fun hasNotificationPermission(): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return true
        return ContextCompat.checkSelfPermission(
            this,
            Manifest.permission.POST_NOTIFICATIONS,
        ) == PackageManager.PERMISSION_GRANTED
    }

    private fun stopPolling() {
        pollRunnable?.let { mainHandler.removeCallbacks(it) }
        pollRunnable = null
        activePairingUrl = null
        activePairingCookie = null
    }

    private fun openWebApp(baseUrl: String) {
        injectWebCookies(baseUrl)
        showLoading()
        pageFailed = false
        val target = buildTargetUrl(baseUrl, pendingPath)
        pendingPath = null
        webView.loadUrl(target)
    }

    private fun showPath(baseUrl: String, path: String) {
        val script = "window.__psstOpen ? (window.__psstOpen(${JSONObject.quote(path)}), true) : false"
        webView.evaluateJavascript(script) { opened ->
            if (opened != "true" && !isDestroyed) webView.loadUrl(buildTargetUrl(baseUrl, path))
        }
    }

    private fun injectWebCookies(baseUrl: String) {
        val manager = CookieManager.getInstance()
        manager.setAcceptCookie(true)
        manager.setAcceptThirdPartyCookies(webView, false)
        val secure = if (baseUrl.startsWith("https://")) "; Secure" else ""
        config.deviceId?.let { id ->
            manager.setCookie(baseUrl, "psst_device=$id; Path=/; HttpOnly; SameSite=Lax$secure")
        }
        config.sessionToken?.let { token ->
            manager.setCookie(baseUrl, "psst_session=$token; Path=/; HttpOnly; SameSite=Lax$secure")
        }
        manager.flush()
    }

    private fun clearWebCookies() {
        val manager = CookieManager.getInstance()
        manager.removeAllCookies(null)
        manager.flush()
    }

    private fun deliverBridgeCallback(callbackId: Int, result: Result<Unit>) {
        mainHandler.post {
            if (isDestroyed) return@post
            val ok = result.isSuccess
            val error = result.exceptionOrNull()?.message?.let { JSONObject.quote(it) } ?: "undefined"
            val script = "window.__psstAndroidCallback && window.__psstAndroidCallback($callbackId, $ok, $error);"
            webView.evaluateJavascript(script, null)
        }
    }

    inner class AndroidBridge {
        @JavascriptInterface
        fun isNotificationsEnabled(): Boolean {
            return config.notificationsEnabled && hasNotificationPermission()
        }

        @JavascriptInterface
        fun enableNotifications(callbackId: Int) {
            mainHandler.post {
                if (isDestroyed) return@post
                if (hasNotificationPermission()) {
                    PushRegistration.enable(this@MainActivity) { result ->
                        deliverBridgeCallback(callbackId, result)
                    }
                } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    pendingNotificationCallbackId = callbackId
                    notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
                }
            }
        }

        @JavascriptInterface
        fun endSession() {
            mainHandler.post {
                val url = config.serverUrl ?: return@post
                val session = config.sessionToken ?: return@post
                if (!isDestroyed) checkSession(url, session)
            }
        }

        @JavascriptInterface
        fun disableNotifications(callbackId: Int) {
            mainHandler.post {
                if (isDestroyed) return@post
                PushRegistration.disable(this@MainActivity) { result ->
                    deliverBridgeCallback(callbackId, result)
                }
            }
        }
    }

    private fun showLoading() {
        loadingOverlay.visibility = View.VISIBLE
        loadingSpinner.alpha = 0f
        loadingSpinner.animate().alpha(1f).setStartDelay(SPINNER_DELAY_MS)
        setupContainer.visibility = View.GONE
        errorOverlay.visibility = View.GONE
        webView.visibility = View.VISIBLE
    }

    private fun showSetup(errorMessage: String?) {
        loadingOverlay.visibility = View.GONE
        errorOverlay.visibility = View.GONE
        webView.visibility = View.GONE
        setupContainer.visibility = View.VISIBLE
        urlForm.visibility = View.VISIBLE
        codeCard.visibility = View.GONE

        if (urlInput.text.isNullOrBlank()) {
            config.serverUrl?.let { urlInput.setText(it) }
        }
        if (errorMessage != null) {
            showSetupError(errorMessage)
        } else {
            hideSetupError()
        }
    }

    private fun showCodeCard(code: String) {
        urlForm.visibility = View.GONE
        codeCard.visibility = View.VISIBLE
        codeText.text = code.chunked(CODE_HALF).joinToString(" ")
        hideSetupError()
    }

    private fun showSetupError(message: String) {
        setupError.text = message
        setupError.visibility = View.VISIBLE
    }

    private fun hideSetupError() {
        setupError.visibility = View.GONE
    }

    private fun failPage(detail: String) {
        pageFailed = true
        showError(detail)
    }

    private fun showError(detail: String) {
        loadingOverlay.visibility = View.GONE
        setupContainer.visibility = View.GONE
        webView.visibility = View.GONE
        errorOverlay.visibility = View.VISIBLE
        errorDetail.text = detail
    }

    private fun isSameOrigin(baseUrl: String, target: Uri): Boolean {
        val base = Uri.parse(baseUrl)
        return base.scheme == target.scheme &&
            base.host.equals(target.host, ignoreCase = true) &&
            effectivePort(base) == effectivePort(target)
    }

    private fun effectivePort(uri: Uri): Int {
        if (uri.port != -1) return uri.port
        return if (uri.scheme == "https") 443 else 80
    }

    private fun extractTargetPath(intent: Intent?): String? {
        val extra = intent?.getStringExtra(EXTRA_PATH)
        if (!extra.isNullOrBlank()) return extra
        val data = intent?.data ?: return null
        val path = data.path ?: return null
        val query = data.query?.let { "?$it" } ?: ""
        return "$path$query"
    }

    private fun buildTargetUrl(baseUrl: String, path: String?): String {
        if (path.isNullOrBlank()) return baseUrl
        val normalizedPath = if (path.startsWith("/")) path else "/$path"
        return "$baseUrl$normalizedPath"
    }

    companion object {
        const val EXTRA_PATH = "path"
        private const val POLL_INTERVAL_MS = 2_000L
        private const val SPINNER_DELAY_MS = 400L
        private const val CODE_HALF = 4
    }
}
