package com.ardiiigamer.rustngo

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.app.DownloadManager
import android.app.SearchManager
import android.app.role.RoleManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Typeface
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.os.Message
import android.text.TextUtils
import android.util.Base64
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.webkit.CookieManager
import android.webkit.GeolocationPermissions
import android.webkit.PermissionRequest
import android.webkit.RenderProcessGoneDetail
import android.webkit.URLUtil
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.BaseAdapter
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.PopupMenu
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.Switch
import android.widget.TextView
import android.widget.Toast
import android.window.OnBackInvokedDispatcher
import android.widget.ArrayAdapter
import android.widget.ListPopupWindow
import android.text.Editable
import android.text.TextWatcher
import androidx.webkit.JavaScriptReplyProxy
import androidx.webkit.ProfileStore
import androidx.webkit.ScriptHandler
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayInputStream
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import android.provider.Settings as SysSettings

/** Un onglet : l'adresse et le titre restent connus même quand sa vue est libérée pour économiser la mémoire. */
class Tab(val id: Int, var url: String, var private: Boolean) {
    var title = ""
    var webView: WebView? = null
    @Volatile var top: String = url
    @Volatile var adblockOn = true
    val blocked = AtomicInteger(0)
    var security = JSONArray()
    var secUrl = ""
    var secDismissed = false
    var early: ScriptHandler? = null
    val scriptletHosts = HashSet<String>()
    var lastUsed = 0L
    var progress = 100
    var loading = false
    var desktop = false
    var fromPopup = false
    /** page Vols : canal de réponse vers la page, et écoute posée sur la vue */
    var volsReply: JavaScriptReplyProxy? = null
    var volsListener = false
}

class BrowserActivity : Activity() {
    companion object {
        const val NEWTAB = ""
        const val VOLS = "rustngo:vols"
        const val PRIVATE_PROFILE = "rustngo-prive"
        const val MAX_LIVE = 5
        const val REQ_FILE = 7
        const val REQ_ROLE = 8
        const val REQ_STORAGE = 9
        val YOUTUBE_ORIGINS = setOf("https://www.youtube.com", "https://m.youtube.com", "https://youtube.com", "https://music.youtube.com")
    }

    private lateinit var settings: Settings
    private lateinit var store: Store
    private lateinit var vols: VolsStore
    private var volsNonce = ""
    private var volsChecking = false
    private var suggestPopup: ListPopupWindow? = null
    private var suggestions: List<Entry> = emptyList()
    private val tabs = mutableListOf<Tab>()
    private var active = 0
    private var nextId = 1
    private val ui = Handler(Looper.getMainLooper())
    private var privateSupported = false
    private var startScriptSupported = false

    private lateinit var root: FrameLayout
    private lateinit var mainBox: LinearLayout
    private lateinit var content: FrameLayout
    private lateinit var fullscreen: FrameLayout
    private lateinit var bar: LinearLayout
    private lateinit var address: EditText
    private lateinit var lock: ImageView
    private lateinit var star: ImageButton
    private lateinit var shieldIcon: ImageView
    private lateinit var shieldCount: TextView
    private lateinit var tabCount: TextView
    private lateinit var progress: ProgressBar
    private lateinit var banner: LinearLayout
    private lateinit var bannerText: TextView

    private var customView: View? = null
    private var customCallback: WebChromeClient.CustomViewCallback? = null
    private var fileCallback: ValueCallback<Array<Uri>>? = null
    private var pendingDownload: (() -> Unit)? = null
    private val badgePending = AtomicBoolean(false)

    // ------------------------------------------------------------------ cycle de vie

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        settings = Settings(this)
        store = Store(this)
        vols = VolsStore(this)
        setContentView(R.layout.activity_browser)
        root = findViewById(R.id.root)
        mainBox = findViewById(R.id.main)
        content = findViewById(R.id.content)
        fullscreen = findViewById(R.id.fullscreen)
        bar = findViewById(R.id.bar)
        address = findViewById(R.id.address)
        lock = findViewById(R.id.lock)
        star = findViewById(R.id.btnStar)
        shieldIcon = findViewById(R.id.shieldIcon)
        shieldCount = findViewById(R.id.shieldCount)
        tabCount = findViewById(R.id.tabCount)
        progress = findViewById(R.id.progress)
        banner = findViewById(R.id.banner)
        bannerText = findViewById(R.id.bannerText)

        privateSupported = WebViewFeature.isFeatureSupported(WebViewFeature.MULTI_PROFILE)
        startScriptSupported = WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)
        deletePrivateProfile()
        setupInsets()
        setupBar()
        setupBack()

        Filters.start(filesDir, settings) { refreshUi() }

        if (settings.restoreTabs) {
            val (urls, act) = store.loadSession()
            for (u in urls) tabs.add(Tab(nextId++, u, false))
            if (tabs.isNotEmpty()) active = act.coerceIn(0, tabs.size - 1)
        }
        if (!handleIntent(intent)) {
            if (tabs.isEmpty()) tabs.add(Tab(nextId++, NEWTAB, false))
            select(active)
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handleIntent(intent)
    }

    override fun onResume() {
        super.onResume()
        current()?.webView?.onResume()
        refreshEarlyScripts()
        refreshUi()
        maybeCheckUpdate()
        if (!volsChecking && vols.due(System.currentTimeMillis())) startVolsCheck(null, 0)
    }

    /** Une fois par jour au plus : nouvelle version de RustNgo publiée sur GitHub ? */
    private fun maybeCheckUpdate() {
        val now = System.currentTimeMillis()
        if (!settings.autoUpdate || now - settings.lastUpdateCheck < 24 * 3600 * 1000L) return
        settings.lastUpdateCheck = now
        Updater.check(this) { info, _ ->
            if (info != null && info.optString("version") != settings.skippedVersion && !isFinishing) Updater.offer(this, info, settings)
        }
    }

    override fun onPause() {
        super.onPause()
        saveSession()
        try {
            CookieManager.getInstance().flush()
        } catch (_: Exception) {
        }
    }

    override fun onDestroy() {
        if (isFinishing) {
            for (t in tabs) destroyWebView(t)
            deletePrivateProfile()
        }
        super.onDestroy()
    }

    private fun saveSession() {
        val keep = tabs.filter { !it.private && it.url.startsWith("http") }
        val cur = current()
        store.saveSession(keep.map { it.url }, keep.indexOf(cur).coerceAtLeast(0))
    }

    /** Lien ouvert depuis une autre appli, recherche ou texte partagé. */
    private fun handleIntent(intent: Intent?): Boolean {
        intent ?: return false
        val target = when (intent.action) {
            Intent.ACTION_VIEW -> intent.dataString
            Intent.ACTION_WEB_SEARCH -> intent.getStringExtra(SearchManager.QUERY)?.let { Core.nToUrl(it, settings.searchEngine) }
            Intent.ACTION_SEND -> intent.getStringExtra(Intent.EXTRA_TEXT)?.let { text ->
                val link = Regex("https?://\\S+").find(text)?.value
                link ?: Core.nToUrl(text, settings.searchEngine)
            }
            else -> null
        }
        if (target.isNullOrBlank()) return false
        openTab(target, private = false, activate = true)
        return true
    }

    // ------------------------------------------------------------------ onglets

    private fun current(): Tab? = tabs.getOrNull(active)

    private fun openTab(url: String, private: Boolean, activate: Boolean, fromPopup: Boolean = false) {
        if (private && !privateSupported) {
            toast("Navigation privée indisponible : mets à jour « Android System WebView » depuis le Play Store.")
            return
        }
        val t = Tab(nextId++, url, private).also { it.fromPopup = fromPopup }
        val at = if (tabs.isEmpty()) 0 else active + 1
        tabs.add(at, t)
        if (activate) select(at) else refreshUi()
    }

    private fun select(i: Int) {
        if (tabs.isEmpty()) return
        active = i.coerceIn(0, tabs.size - 1)
        val t = tabs[active]
        val fresh = t.webView == null
        val wv = ensureWebView(t)
        for (o in tabs) if (o !== t) o.webView?.onPause()
        content.removeAllViews()
        content.addView(wv, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        wv.onResume()
        t.lastUsed = System.currentTimeMillis()
        if (fresh) load(t, t.url)
        refreshUi()
    }

    private fun closeTab(i: Int) {
        val t = tabs.getOrNull(i) ?: return
        destroyWebView(t)
        tabs.removeAt(i)
        if (t.private && tabs.none { it.private }) deletePrivateProfile()
        if (tabs.isEmpty()) tabs.add(Tab(nextId++, NEWTAB, false))
        if (active >= tabs.size || i < active) active = (active - 1).coerceAtLeast(0)
        select(active)
    }

    private fun ensureWebView(t: Tab): WebView {
        t.webView?.let { return it }
        // mémoire limitée : on libère les vues des onglets les plus anciens
        val live = tabs.filter { it.webView != null && it !== t }.sortedBy { it.lastUsed }
        if (live.size >= MAX_LIVE) live.take(live.size - MAX_LIVE + 1).forEach { destroyWebView(it) }
        val wv = createWebView(t)
        t.webView = wv
        return wv
    }

    private fun destroyWebView(t: Tab) {
        val wv = t.webView ?: return
        t.webView = null
        t.early = null
        t.scriptletHosts.clear()
        (wv.parent as? ViewGroup)?.removeView(wv)
        try {
            wv.stopLoading()
            wv.destroy()
        } catch (_: Exception) {
        }
    }

    private fun deletePrivateProfile() {
        if (!privateSupported) return
        try {
            ProfileStore.getInstance().deleteProfile(PRIVATE_PROFILE)
        } catch (_: Exception) {
        }
    }

    /** Onglet privé dans le même onglet : on recrée sa vue dans un profil à part, effacé ensuite. */
    private fun togglePrivate() {
        val t = current() ?: return
        if (!t.private && !privateSupported) {
            toast("Navigation privée indisponible : mets à jour « Android System WebView » depuis le Play Store.")
            return
        }
        destroyWebView(t)
        t.private = !t.private
        if (!t.private && tabs.none { it.private }) deletePrivateProfile()
        select(active)
        toast(if (t.private) "Onglet en navigation privée : rien ne sera gardé." else "Navigation privée terminée pour cet onglet.")
    }

    private fun load(t: Tab, url: String) {
        val wv = t.webView ?: return
        if (url.isEmpty() || url == NEWTAB) {
            t.url = NEWTAB
            t.top = ""
            wv.loadDataWithBaseURL("about:blank", newTabHtml(), "text/html", "utf-8", null)
            return
        }
        if (url == VOLS) {
            t.url = VOLS
            t.top = ""
            if (!t.volsListener && WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) {
                WebViewCompat.addWebMessageListener(wv, "RustNgoVols", setOf("*")) { _, message, _, isMainFrame, reply ->
                    if (isMainFrame) onVolsMessage(t, message.data ?: "", reply)
                }
                t.volsListener = true
            }
            wv.loadDataWithBaseURL("about:blank", volsHtml(), "text/html", "utf-8", null)
            return
        }
        stopVolsListener(t)
        t.url = url
        prepareScriptlets(t, url)
        wv.loadUrl(url)
    }

    private fun navigate(input: String) {
        suggestPopup?.dismiss()
        val text = input.trim()
        if (text.isEmpty()) return
        val url = Core.nToUrl(text, settings.searchEngine)
        val t = current() ?: return
        ensureWebView(t)
        load(t, url)
        address.clearFocus()
        hideKeyboard()
        refreshUi()
    }

    // ------------------------------------------------------------------ vue web

    private fun createWebView(t: Tab): WebView {
        val wv = WebView(this)
        if (t.private && privateSupported) {
            ProfileStore.getInstance().getOrCreateProfile(PRIVATE_PROFILE)
            WebViewCompat.setProfile(wv, PRIVATE_PROFILE)
        }
        val s = wv.settings
        s.javaScriptEnabled = true
        s.domStorageEnabled = true
        s.setSupportMultipleWindows(true)
        s.javaScriptCanOpenWindowsAutomatically = false
        s.loadWithOverviewMode = true
        s.useWideViewPort = true
        s.builtInZoomControls = true
        s.displayZoomControls = false
        s.setGeolocationEnabled(false)
        s.allowFileAccess = false
        if (t.desktop) s.userAgentString = desktopAgent(s.userAgentString)
        try {
            val cm = if (t.private && privateSupported) WebViewCompat.getProfile(wv).cookieManager else CookieManager.getInstance()
            cm.setAcceptThirdPartyCookies(wv, !settings.blockThirdPartyCookies)
        } catch (_: Exception) {
        }
        if (startScriptSupported) {
            t.early = WebViewCompat.addDocumentStartJavaScript(wv, Core.nEarlyScript(settings.adblock, settings.allowJson()), setOf("*"))
        }
        wv.webViewClient = Client(t)
        wv.webChromeClient = Chrome(t)
        wv.setDownloadListener { url, agent, disposition, mime, _ -> download(t, url, agent, disposition, mime) }
        wv.setOnLongClickListener { longPress(t, wv) }
        return wv
    }

    private fun desktopAgent(ua: String): String =
        ua.replace(Regex("\\(Linux; Android [^)]*\\)"), "(X11; Linux x86_64)").replace(" Mobile", "")

    /** Les scriptlets anti-anti-bloqueur doivent s'exécuter avant les scripts du site : on les inscrit pour son origine. */
    private fun prepareScriptlets(t: Tab, url: String) {
        if (!startScriptSupported || !Filters.ready || !settings.adblock) return
        val wv = t.webView ?: return
        // module anti-pubs YouTube, inscrit une fois par vue
        if (Filters.youtube.isNotEmpty() && t.scriptletHosts.add("#youtube")) {
            try {
                WebViewCompat.addDocumentStartJavaScript(wv, Filters.youtube, YOUTUBE_ORIGINS)
            } catch (_: Exception) {
            }
        }
        val host = Uri.parse(url).host ?: return
        if (!url.startsWith("http") || !t.scriptletHosts.add(host)) return
        if (settings.siteAllowed(Core.nHost(url))) return
        val js = Core.nScriptlets(url) ?: return
        try {
            WebViewCompat.addDocumentStartJavaScript(wv, js, setOf("https://$host", "http://$host"))
        } catch (_: Exception) {
        }
    }

    /** Après un changement de réglage (bloqueur, sites exclus) : les scripts de démarrage sont réinscrits. */
    private fun refreshEarlyScripts() {
        if (!startScriptSupported) return
        val script = Core.nEarlyScript(settings.adblock, settings.allowJson())
        for (t in tabs) {
            val wv = t.webView ?: continue
            try {
                t.early?.remove()
                t.early = WebViewCompat.addDocumentStartJavaScript(wv, script, setOf("*"))
            } catch (_: Exception) {
            }
        }
    }

    private inner class Client(val t: Tab) : WebViewClient() {
        override fun shouldInterceptRequest(view: WebView, req: WebResourceRequest): WebResourceResponse? {
            if (!Filters.ready || !t.adblockOn || req.isForMainFrame) return null
            val url = req.url.toString()
            if (!url.startsWith("http")) return null
            val source = t.top.ifEmpty { url }
            val verdict = Core.nCheck(url, source, requestType(req)) ?: return null
            t.blocked.incrementAndGet()
            if (badgePending.compareAndSet(false, true)) ui.postDelayed({ badgePending.set(false); refreshUi() }, 250)
            return if (verdict.startsWith("data:")) dataResponse(verdict) else blockedResponse()
        }

        override fun shouldOverrideUrlLoading(view: WebView, req: WebResourceRequest): Boolean {
            val url = req.url.toString()
            when (req.url.scheme?.lowercase()) {
                "http", "https" -> {
                    if (req.isForMainFrame) {
                        // redirection forcée vers une régie (sans clic de ta part)
                        if (t.adblockOn && Filters.ready && !req.hasGesture() && Core.nIsAdPopup(url, t.top)) {
                            t.blocked.incrementAndGet()
                            refreshUi()
                            return true
                        }
                        prepareScriptlets(t, url)
                    }
                    return false
                }
                "about", "data", "blob", "javascript" -> return false
            }
            openExternal(url)
            return true
        }

        override fun onPageStarted(view: WebView, url: String, favicon: Bitmap?) = pageStarted(t, url)

        override fun onPageCommitVisible(view: WebView, url: String) = injectCosmetic(t, view, url)

        override fun onPageFinished(view: WebView, url: String) = pageFinished(t, view, url)

        override fun doUpdateVisitedHistory(view: WebView, url: String, isReload: Boolean) {
            if (url.startsWith("http")) {
                t.url = url
                t.top = url
                if (t === current()) refreshUi()
            }
        }

        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
            // le moteur de la page s'est arrêté (mémoire) : on recrée la vue au lieu de fermer l'appli
            destroyWebView(t)
            if (t === current()) select(active)
            return true
        }
    }

    private fun requestType(req: WebResourceRequest): String {
        val accept = (req.requestHeaders["Accept"] ?: req.requestHeaders["accept"] ?: "").lowercase()
        val path = (req.url.path ?: "").lowercase()
        return when {
            accept.startsWith("text/css") || path.endsWith(".css") -> "stylesheet"
            accept.startsWith("image/") || Regex("\\.(png|jpe?g|gif|webp|avif|svg|ico)$").containsMatchIn(path) -> "image"
            accept.startsWith("text/html") -> "subdocument"
            path.endsWith(".js") || path.endsWith(".mjs") -> "script"
            Regex("\\.(woff2?|ttf|otf)$").containsMatchIn(path) -> "font"
            Regex("\\.(mp4|webm|m3u8|ts|mp3|m4a|aac)$").containsMatchIn(path) -> "media"
            accept.contains("json") -> "xmlhttprequest"
            accept == "*/*" || accept.isEmpty() -> "script"
            else -> "xmlhttprequest"
        }
    }

    private fun blockedResponse() =
        WebResourceResponse("text/plain", "utf-8", 403, "Blocked", mapOf("Access-Control-Allow-Origin" to "*"), ByteArrayInputStream(ByteArray(0)))

    private fun dataResponse(data: String): WebResourceResponse {
        return try {
            val comma = data.indexOf(',')
            val meta = data.substring(5, comma)
            val b64 = meta.endsWith(";base64")
            val mime = meta.removeSuffix(";base64").substringBefore(';').ifEmpty { "text/plain" }
            val body = data.substring(comma + 1)
            val bytes = if (b64) Base64.decode(body, Base64.DEFAULT) else Uri.decode(body).toByteArray()
            WebResourceResponse(mime, "utf-8", 200, "OK", mapOf("Access-Control-Allow-Origin" to "*"), ByteArrayInputStream(bytes))
        } catch (_: Exception) {
            blockedResponse()
        }
    }

    private fun pageStarted(t: Tab, url: String) {
        if (url != "about:blank") stopVolsListener(t)
        if (url.startsWith("http")) {
            t.url = url
            t.top = url
        } else if (url == "about:blank") {
            // page intégrée : Nouvel onglet (y compris en revenant en arrière) ou Vols
            if (t.url != VOLS) t.url = NEWTAB
            t.top = ""
        }
        t.blocked.set(0)
        t.loading = true
        t.adblockOn = settings.adblock && !settings.siteAllowed(Core.nHost(url))
        if (t.secUrl != url) {
            t.security = JSONArray()
            t.secDismissed = false
        }
        if (t === current()) refreshUi()
    }

    private fun injectCosmetic(t: Tab, view: WebView, url: String) {
        if (!t.adblockOn || !Filters.ready || !url.startsWith("http")) return
        Core.nCosmetic(url)?.let { view.evaluateJavascript(it, null) }
    }

    private fun pageFinished(t: Tab, view: WebView, url: String) {
        t.loading = false
        if (url.startsWith("http")) {
            t.url = view.url ?: url
            if (!t.private) store.addHistory(t.url, view.title ?: "", settings.historyDays)
            injectCosmetic(t, view, url)
            if (settings.securityChecks && Filters.security.isNotEmpty()) {
                // contrôle passif : lit seulement ce que la page affiche
                view.evaluateJavascript(Filters.security) { res ->
                    t.security = try { JSONArray(Core.nAssess(url, res ?: "")) } catch (_: Exception) { JSONArray() }
                    t.secUrl = url
                    if (t === current()) refreshUi()
                }
            }
        }
        if (t === current()) refreshUi()
    }

    private inner class Chrome(val t: Tab) : WebChromeClient() {
        override fun onProgressChanged(view: WebView, newProgress: Int) {
            t.progress = newProgress
            if (t === current()) showProgress(t)
        }

        override fun onReceivedTitle(view: WebView, title: String?) {
            t.title = title ?: ""
            if (!t.private) store.setTitle(t.url, t.title)
        }

        override fun onCreateWindow(view: WebView, isDialog: Boolean, isUserGesture: Boolean, resultMsg: Message): Boolean {
            if (!isUserGesture) {
                // fenêtre ouverte sans clic : bloquée
                t.blocked.incrementAndGet()
                refreshUi()
                return false
            }
            val temp = WebView(this@BrowserActivity)
            if (t.private && privateSupported) WebViewCompat.setProfile(temp, PRIVATE_PROFILE)
            var done = false
            fun handle(u: String) {
                if (done) return
                done = true
                ui.post { temp.destroy() }
                popupTarget(t, u)
            }
            temp.webViewClient = object : WebViewClient() {
                override fun shouldOverrideUrlLoading(v: WebView, r: WebResourceRequest): Boolean {
                    handle(r.url.toString())
                    return true
                }

                override fun onPageStarted(v: WebView, url: String, favicon: Bitmap?) {
                    if (url != "about:blank") {
                        v.stopLoading()
                        handle(url)
                    }
                }

                override fun onRenderProcessGone(v: WebView, detail: RenderProcessGoneDetail): Boolean {
                    done = true
                    return true
                }
            }
            ui.postDelayed({ if (!done) { done = true; temp.destroy() } }, 15_000)
            (resultMsg.obj as WebView.WebViewTransport).webView = temp
            resultMsg.sendToTarget()
            return true
        }

        override fun onShowCustomView(view: View, callback: CustomViewCallback) = enterFullscreen(view, callback)

        override fun onHideCustomView() = exitFullscreen()

        override fun onShowFileChooser(webView: WebView, filePathCallback: ValueCallback<Array<Uri>>, fileChooserParams: FileChooserParams): Boolean {
            fileCallback?.onReceiveValue(null)
            fileCallback = filePathCallback
            return try {
                @Suppress("DEPRECATION")
                startActivityForResult(fileChooserParams.createIntent(), REQ_FILE)
                true
            } catch (_: Exception) {
                fileCallback = null
                false
            }
        }

        override fun onPermissionRequest(request: PermissionRequest) {
            // caméra et micro : pas encore pris en charge dans cette version
            request.deny()
        }

        override fun onGeolocationPermissionsShowPrompt(origin: String, callback: GeolocationPermissions.Callback) {
            callback.invoke(origin, false, false)
        }
    }

    private fun popupTarget(t: Tab, url: String) {
        if (t.adblockOn && Filters.ready && Core.nIsAdPopup(url, t.top)) {
            t.blocked.incrementAndGet()
            refreshUi()
            toast("Fenêtre publicitaire bloquée")
            return
        }
        openTab(url, t.private, activate = true, fromPopup = true)
    }

    private fun openExternal(url: String) {
        try {
            val intent = if (url.startsWith("intent:")) Intent.parseUri(url, Intent.URI_INTENT_SCHEME) else Intent(Intent.ACTION_VIEW, Uri.parse(url))
            intent.addCategory(Intent.CATEGORY_BROWSABLE)
            intent.component = null
            intent.selector = null
            startActivity(intent)
        } catch (_: Exception) {
            // appli absente : une adresse de secours est parfois fournie
            val fallback = Regex("S\\.browser_fallback_url=([^;]+)").find(url)?.groupValues?.get(1)
            if (fallback != null) current()?.let { load(it, Uri.decode(fallback)) } else toast("Aucune appli ne peut ouvrir ce lien.")
        }
    }

    // ------------------------------------------------------------------ plein écran

    private fun enterFullscreen(view: View, callback: WebChromeClient.CustomViewCallback) {
        if (customView != null) {
            callback.onCustomViewHidden()
            return
        }
        customView = view
        customCallback = callback
        fullscreen.addView(view, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        fullscreen.visibility = View.VISIBLE
        mainBox.visibility = View.INVISIBLE
        setSystemBars(false)
        root.requestApplyInsets()
    }

    private fun exitFullscreen() {
        val v = customView ?: return
        fullscreen.removeView(v)
        fullscreen.visibility = View.GONE
        mainBox.visibility = View.VISIBLE
        setSystemBars(true)
        customCallback?.onCustomViewHidden()
        customView = null
        customCallback = null
        root.requestApplyInsets()
    }

    private fun setSystemBars(show: Boolean) {
        if (Build.VERSION.SDK_INT >= 30) {
            val c = window.insetsController ?: return
            if (show) {
                c.show(WindowInsets.Type.systemBars())
            } else {
                c.systemBarsBehavior = WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                c.hide(WindowInsets.Type.systemBars())
            }
        } else {
            @Suppress("DEPRECATION")
            window.decorView.systemUiVisibility = if (show) View.SYSTEM_UI_FLAG_VISIBLE else
                (View.SYSTEM_UI_FLAG_FULLSCREEN or View.SYSTEM_UI_FLAG_HIDE_NAVIGATION or View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY)
        }
    }

    private fun setupInsets() {
        if (Build.VERSION.SDK_INT < 30) return
        window.setDecorFitsSystemWindows(false)
        root.setOnApplyWindowInsetsListener { v, insets ->
            if (customView != null) {
                v.setPadding(0, 0, 0, 0)
            } else {
                val b = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.ime() or WindowInsets.Type.displayCutout())
                v.setPadding(b.left, b.top, b.right, b.bottom)
            }
            insets
        }
    }

    // ------------------------------------------------------------------ barre d'outils

    private fun setupBar() {
        address.setOnEditorActionListener { _, actionId, event ->
            if (actionId == EditorInfo.IME_ACTION_GO || (event?.keyCode == KeyEvent.KEYCODE_ENTER && event.action == KeyEvent.ACTION_DOWN)) {
                navigate(address.text.toString())
                true
            } else false
        }
        address.setOnFocusChangeListener { _, has ->
            if (!has) {
                suggestPopup?.dismiss()
                refreshUi()
            }
        }
        address.addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
            override fun afterTextChanged(s: Editable?) {
                if (address.hasFocus()) showSuggestions(s?.toString() ?: "")
            }
        })
        findViewById<View>(R.id.btnTabs).setOnClickListener { showTabs() }
        findViewById<View>(R.id.btnTabs).setOnLongClickListener { openTab(NEWTAB, false, true); true }
        findViewById<View>(R.id.btnMenu).setOnClickListener { showMenu(it) }
        findViewById<View>(R.id.btnShield).setOnClickListener { showShield() }
        lock.setOnClickListener { showShield() }
        star.setOnClickListener {
            val t = current() ?: return@setOnClickListener
            if (!t.url.startsWith("http")) return@setOnClickListener
            val added = store.toggleBookmark(t.url, t.title.ifBlank { t.url })
            toast(if (added) "Ajouté aux favoris" else "Retiré des favoris")
            refreshUi()
        }
        findViewById<View>(R.id.bannerDetails).setOnClickListener { showShield() }
        findViewById<View>(R.id.bannerClose).setOnClickListener {
            current()?.secDismissed = true
            refreshUi()
        }
    }

    /** Favoris et pages déjà visitées qui correspondent à ce qui est tapé. */
    private fun showSuggestions(text: String) {
        suggestions = store.suggest(text, 6)
        if (suggestions.isEmpty()) {
            suggestPopup?.dismiss()
            return
        }
        val popup = suggestPopup ?: ListPopupWindow(this).also { p ->
            p.anchorView = bar
            p.isModal = false
            p.inputMethodMode = ListPopupWindow.INPUT_METHOD_NEEDED
            p.setOnItemClickListener { _, _, pos, _ ->
                val e = suggestions.getOrNull(pos) ?: return@setOnItemClickListener
                p.dismiss()
                navigate(e.url)
            }
            suggestPopup = p
        }
        val labels = suggestions.map { e -> (if (store.isBookmarked(e.url)) "★ " else "") + e.title.ifBlank { e.url } + "\n" + e.url.removePrefix("https://").removePrefix("www.") }
        popup.setAdapter(object : ArrayAdapter<String>(this, android.R.layout.simple_list_item_1, labels) {
            override fun getView(position: Int, convertView: View?, parent: ViewGroup): View {
                val v = super.getView(position, convertView, parent) as TextView
                v.maxLines = 2
                v.ellipsize = TextUtils.TruncateAt.END
                v.textSize = 14f
                return v
            }
        })
        popup.width = bar.width
        if (!popup.isShowing) popup.show()
    }

    private fun setupBack() {
        if (Build.VERSION.SDK_INT >= 33) {
            onBackInvokedDispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT) { handleBack() }
        }
    }

    @Deprecated("Remplacé par OnBackInvokedCallback à partir d'Android 13")
    override fun onBackPressed() = handleBack()

    private fun handleBack() {
        if (customView != null) {
            exitFullscreen()
            return
        }
        if (address.hasFocus()) {
            address.clearFocus()
            hideKeyboard()
            return
        }
        val t = current()
        val wv = t?.webView
        if (wv != null && wv.canGoBack()) {
            wv.goBack()
            return
        }
        if (t != null && t.fromPopup && tabs.size > 1) {
            closeTab(active)
            return
        }
        moveTaskToBack(true)
    }

    private fun refreshUi() {
        val t = current() ?: return
        if (!address.hasFocus()) address.setText(if (t.url == NEWTAB || t.url == VOLS) "" else t.url)
        tabCount.text = if (tabs.size > 99) ":D" else tabs.size.toString()
        val n = t.blocked.get()
        shieldCount.visibility = if (t.adblockOn && n > 0) View.VISIBLE else View.GONE
        shieldCount.text = if (n > 99) "99+" else n.toString()
        shieldIcon.setImageResource(if (t.adblockOn && settings.adblock) R.drawable.ic_shield else R.drawable.ic_shield_off)
        val level = securityLevel(t)
        val web = t.url.startsWith("http")
        lock.setImageResource(
            when {
                !web -> R.drawable.ic_search
                level >= 2 || t.url.startsWith("http://") -> R.drawable.ic_warn
                else -> R.drawable.ic_lock
            }
        )
        lock.imageTintList = when {
            web && level >= 3 -> ColorStateList.valueOf(getColor(R.color.danger))
            web && level == 2 -> ColorStateList.valueOf(getColor(R.color.warn))
            else -> null
        }
        star.visibility = if (web) View.VISIBLE else View.GONE
        star.imageTintList = if (web && store.isBookmarked(t.url)) ColorStateList.valueOf(getColor(R.color.brand)) else null
        bar.setBackgroundColor(getColor(if (t.private) R.color.private_bar else R.color.bar))
        address.hint = if (t.private) "Navigation privée : rien n'est gardé" else getString(R.string.address_hint)
        showProgress(t)
        val warning = securityWarning(t)
        banner.visibility = if (warning != null && customView == null) View.VISIBLE else View.GONE
        if (warning != null) bannerText.text = warning
    }

    private fun showProgress(t: Tab) {
        progress.progress = t.progress
        progress.visibility = if (t.loading && t.progress < 100) View.VISIBLE else View.INVISIBLE
    }

    private fun securityLevel(t: Tab): Int {
        if (t.secUrl != t.url) return 0
        var max = 0
        for (i in 0 until t.security.length()) max = maxOf(max, t.security.getJSONObject(i).optInt("level"))
        return max
    }

    private fun securityWarning(t: Tab): String? {
        if (!settings.securityChecks || t.secDismissed || t.secUrl != t.url || !t.url.startsWith("http")) return null
        val host = Core.nHost(t.url)
        if (settings.securityIgnored.any { host == it || host.endsWith(".$it") }) return null
        val high = (0 until t.security.length()).map { t.security.getJSONObject(it) }.filter { it.optInt("level") >= 3 }.map { it.optString("title") }
        if (high.isEmpty()) return null
        return "⚠ Faille détectée sur $host : ${high.joinToString(" · ")}. Évite d'y saisir mot de passe ou carte bancaire."
    }

    // ------------------------------------------------------------------ menus et fenêtres

    private fun showMenu(anchor: View) {
        val t = current() ?: return
        val m = PopupMenu(this, anchor)
        val items = listOf(
            1 to "Nouvel onglet",
            2 to "Nouvel onglet privé",
            13 to "✈ Vols pas chers",
            3 to if (t.private) "Quitter la navigation privée" else "Passer cet onglet en privé",
            4 to "Actualiser",
            5 to "Page suivante",
            6 to "Favoris",
            7 to "Historique",
            8 to "Téléchargements",
            9 to "Partager la page",
            10 to if (t.desktop) "Version mobile du site" else "Version pour ordinateur",
            11 to "Navigateur par défaut",
            12 to "Réglages",
        )
        for ((order, pair) in items.withIndex()) m.menu.add(0, pair.first, order, pair.second)
        m.menu.findItem(5).isEnabled = t.webView?.canGoForward() == true
        m.setOnMenuItemClickListener {
            when (it.itemId) {
                1 -> openTab(NEWTAB, false, true)
                2 -> openTab(NEWTAB, true, true)
                13 -> {
                    val i = tabs.indexOfFirst { it.url == VOLS }
                    if (i >= 0) select(i) else openTab(VOLS, t.private, true)
                }
                3 -> togglePrivate()
                4 -> t.webView?.reload()
                5 -> t.webView?.goForward()
                6 -> showBookmarks()
                7 -> showHistory()
                8 -> openDownloads()
                9 -> share(t.url, t.title)
                10 -> {
                    t.desktop = !t.desktop
                    destroyWebView(t)
                    select(active)
                }
                11 -> askDefaultBrowser()
                12 -> startActivity(Intent(this, SettingsActivity::class.java))
            }
            true
        }
        m.show()
    }

    private fun showTabs() {
        lateinit var dialog: AlertDialog
        val adapter = object : BaseAdapter() {
            override fun getCount() = tabs.size
            override fun getItem(position: Int) = tabs[position]
            override fun getItemId(position: Int) = tabs[position].id.toLong()
            override fun getView(position: Int, convertView: View?, parent: ViewGroup): View {
                val t = tabs[position]
                val row = LinearLayout(this@BrowserActivity).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    setPadding(dp(18), dp(8), dp(6), dp(8))
                    if (position == active) setBackgroundColor(getColor(R.color.bar))
                }
                val texts = LinearLayout(this@BrowserActivity).apply { orientation = LinearLayout.VERTICAL }
                texts.addView(TextView(this@BrowserActivity).apply {
                    text = (if (t.private) "Privé · " else "") + t.title.ifBlank { if (t.url == NEWTAB) "Nouvel onglet" else if (t.url == VOLS) "Vols pas chers" else t.url }
                    setTextColor(getColor(R.color.text))
                    textSize = 15f
                    maxLines = 1
                    ellipsize = TextUtils.TruncateAt.END
                    if (position == active) setTypeface(typeface, Typeface.BOLD)
                })
                texts.addView(TextView(this@BrowserActivity).apply {
                    text = if (t.url == NEWTAB || t.url == VOLS) "" else Core.nHost(t.url)
                    setTextColor(getColor(R.color.muted))
                    textSize = 12f
                    maxLines = 1
                })
                row.addView(texts, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                row.addView(ImageButton(this@BrowserActivity).apply {
                    setImageResource(R.drawable.ic_close)
                    setBackgroundColor(Color.TRANSPARENT)
                    contentDescription = "Fermer l'onglet"
                    setOnClickListener {
                        closeTab(position)
                        notifyDataSetChanged()
                        dialog.setTitle("Onglets (${tabs.size})")
                    }
                }, LinearLayout.LayoutParams(dp(44), dp(44)))
                return row
            }
        }
        dialog = AlertDialog.Builder(this)
            .setTitle("Onglets (${tabs.size})")
            .setAdapter(adapter) { _, which -> select(which) }
            .setPositiveButton("Nouvel onglet") { _, _ -> openTab(NEWTAB, false, true) }
            .setNeutralButton("Onglet privé") { _, _ -> openTab(NEWTAB, true, true) }
            .create()
        dialog.show()
    }

    private fun showEntries(title: String, list: List<Entry>, onDelete: (Entry) -> Unit, extra: (AlertDialog.Builder) -> Unit = {}) {
        if (list.isEmpty()) {
            AlertDialog.Builder(this).setTitle(title).setMessage("Rien pour le moment.").setPositiveButton("OK", null).also(extra).show()
            return
        }
        val labels = list.map { (it.title.ifBlank { it.url }) + "\n" + Core.nHost(it.url) }.toTypedArray()
        val b = AlertDialog.Builder(this).setTitle(title)
            .setItems(labels) { _, which ->
                val t = current() ?: return@setItems
                ensureWebView(t)
                load(t, list[which].url)
                refreshUi()
            }
            .setNegativeButton("Fermer", null)
        extra(b)
        val d = b.show()
        d.listView?.setOnItemLongClickListener { _, _, pos, _ ->
            AlertDialog.Builder(this).setMessage("Supprimer « ${list[pos].title.ifBlank { list[pos].url }} » ?")
                .setPositiveButton("Supprimer") { _, _ ->
                    onDelete(list[pos])
                    d.dismiss()
                }.setNegativeButton("Annuler", null).show()
            true
        }
    }

    private fun showBookmarks() = showEntries("Favoris", store.bookmarks.toList(), { store.removeBookmark(it); refreshUi() })

    private fun showHistory() = showEntries("Historique", store.history.asReversed().take(300), { store.removeHistory(it) }) { b ->
        b.setNeutralButton("Tout effacer") { _, _ ->
            AlertDialog.Builder(this).setMessage("Effacer tout l'historique ?")
                .setPositiveButton("Effacer") { _, _ -> store.clearHistory(); toast("Historique effacé") }
                .setNegativeButton("Annuler", null).show()
        }
    }

    /** Bouclier : éléments bloqués, bloqueur sur ce site, sécurité du site, listes. */
    private fun showShield() {
        val t = current() ?: return
        val host = Core.nHost(t.url)
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(22), dp(8), dp(22), dp(8))
        }
        fun text(s: String, size: Float = 14f, color: Int = R.color.text, bold: Boolean = false, top: Int = 0) =
            TextView(this).apply {
                text = s
                textSize = size
                setTextColor(getColor(color))
                if (bold) setTypeface(typeface, Typeface.BOLD)
                setPadding(0, dp(top), 0, 0)
            }.also { box.addView(it) }

        text("${t.blocked.get()} élément(s) bloqué(s) sur cette page", 17f, bold = true)
        if (t.url.startsWith("http")) {
            val sw = Switch(this).apply {
                text = "Bloqueur actif sur $host"
                isChecked = settings.adblock && !settings.siteAllowed(host)
                isEnabled = settings.adblock
                setPadding(0, dp(12), 0, dp(4))
                setOnCheckedChangeListener { _, on ->
                    settings.allowlist = if (on) settings.allowlist - host else settings.allowlist + host
                    refreshEarlyScripts()
                    t.webView?.reload()
                }
            }
            box.addView(sw)
            if (!settings.adblock) text("Le bloqueur est coupé partout (Réglages).", 12f, R.color.muted)
        }
        if (t.url.startsWith("http") && settings.securityChecks) {
            val level = securityLevel(t)
            val (verdict, color) = when {
                t.secUrl != t.url -> "Analyse en cours…" to R.color.muted
                level >= 3 -> "Failles importantes détectées" to R.color.danger
                level >= 1 -> "Points faibles détectés" to R.color.warn
                else -> "Aucune faille visible" to R.color.ok
            }
            text("Sécurité du site", 13f, R.color.muted, bold = true, top = 18)
            text(verdict, 16f, color, bold = true, top = 4)
            for (i in 0 until t.security.length()) {
                val f = t.security.getJSONObject(i)
                text("[${f.optString("name")}] ${f.optString("title")}", 14f, bold = true, top = 10)
                text(f.optString("detail"), 13f, R.color.muted)
            }
            text("Analyse passive : rien n'est envoyé au site.", 12f, R.color.muted, top = 10)
        }
        text("Listes de filtres : ${settings.listsStatus.ifBlank { "chargement…" }}", 12f, R.color.muted, top = 18)
        val b = AlertDialog.Builder(this)
            .setView(ScrollView(this).apply { addView(box) })
            .setPositiveButton("Fermer", null)
            .setNeutralButton("Mettre à jour les listes") { _, _ ->
                toast("Mise à jour des listes…")
                Filters.updateAsync(settings) { toast("Listes à jour : ${settings.listsStatus}"); refreshUi() }
            }
        if (securityLevel(t) >= 3 && t.url.startsWith("http")) {
            b.setNegativeButton("Ne plus avertir ici") { _, _ ->
                settings.securityIgnored = settings.securityIgnored + host
                refreshUi()
            }
        }
        b.show()
    }

    private fun longPress(t: Tab, wv: WebView): Boolean {
        val r = wv.hitTestResult
        val url = r.extra ?: return false
        val options: List<Pair<String, () -> Unit>> = when (r.type) {
            WebView.HitTestResult.SRC_ANCHOR_TYPE -> listOf(
                "Ouvrir dans un nouvel onglet" to { openTab(url, t.private, activate = false); toast("Ouvert dans un nouvel onglet") },
                "Ouvrir dans un onglet privé" to { openTab(url, true, activate = true) },
                "Copier le lien" to { copy(url) },
                "Partager le lien" to { share(url, "") },
            )
            WebView.HitTestResult.IMAGE_TYPE, WebView.HitTestResult.SRC_IMAGE_ANCHOR_TYPE -> listOf(
                "Ouvrir l'image dans un nouvel onglet" to { openTab(url, t.private, activate = true) },
                "Télécharger l'image" to { download(t, url, wv.settings.userAgentString, null, null) },
                "Copier l'adresse de l'image" to { copy(url) },
            )
            else -> return false
        }
        AlertDialog.Builder(this).setTitle(url).setItems(options.map { it.first }.toTypedArray()) { _, i -> options[i].second() }.show()
        return true
    }

    // ------------------------------------------------------------------ téléchargements, partage, défaut

    private fun download(t: Tab, url: String, agent: String?, disposition: String?, mime: String?) {
        if (!url.startsWith("http")) {
            toast("Ce type de téléchargement n'est pas encore pris en charge.")
            return
        }
        val go = {
            try {
                val name = URLUtil.guessFileName(url, disposition, mime)
                val req = DownloadManager.Request(Uri.parse(url))
                if (mime != null) req.setMimeType(mime)
                if (agent != null) req.addRequestHeader("User-Agent", agent)
                val cookies = try {
                    val wv = t.webView
                    if (t.private && privateSupported && wv != null) WebViewCompat.getProfile(wv).cookieManager.getCookie(url) else CookieManager.getInstance().getCookie(url)
                } catch (_: Exception) {
                    null
                }
                if (cookies != null) req.addRequestHeader("Cookie", cookies)
                req.setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
                req.setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, name)
                (getSystemService(DOWNLOAD_SERVICE) as DownloadManager).enqueue(req)
                toast("Téléchargement de $name…")
            } catch (e: Exception) {
                toast("Téléchargement impossible : ${e.message}")
            }
        }
        if (Build.VERSION.SDK_INT < 29 && checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) != PackageManager.PERMISSION_GRANTED) {
            pendingDownload = go
            requestPermissions(arrayOf(Manifest.permission.WRITE_EXTERNAL_STORAGE), REQ_STORAGE)
            return
        }
        go()
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == REQ_STORAGE) {
            if (grantResults.firstOrNull() == PackageManager.PERMISSION_GRANTED) pendingDownload?.invoke()
            else toast("Sans accès au stockage, le fichier ne peut pas être enregistré.")
            pendingDownload = null
        }
    }

    @Deprecated("API Activity classique")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        @Suppress("DEPRECATION")
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode == REQ_FILE) {
            fileCallback?.onReceiveValue(WebChromeClient.FileChooserParams.parseResult(resultCode, data))
            fileCallback = null
        }
    }

    private fun openDownloads() {
        try {
            startActivity(Intent(DownloadManager.ACTION_VIEW_DOWNLOADS))
        } catch (_: Exception) {
            toast("Ouvre l'appli Fichiers, dossier Téléchargements.")
        }
    }

    private fun share(url: String, title: String) {
        if (!url.startsWith("http")) return
        val i = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, url)
        if (title.isNotBlank()) i.putExtra(Intent.EXTRA_SUBJECT, title)
        startActivity(Intent.createChooser(i, "Partager"))
    }

    private fun copy(text: String) {
        (getSystemService(CLIPBOARD_SERVICE) as ClipboardManager).setPrimaryClip(ClipData.newPlainText("lien", text))
        toast("Lien copié")
    }

    /** Android ne laisse aucune appli se désigner seule : on ouvre le choix du système. */
    private fun askDefaultBrowser() {
        if (Build.VERSION.SDK_INT >= 29) {
            val rm = getSystemService(RoleManager::class.java)
            if (rm != null && rm.isRoleAvailable(RoleManager.ROLE_BROWSER)) {
                if (rm.isRoleHeld(RoleManager.ROLE_BROWSER)) {
                    toast("RustNgo est déjà ton navigateur par défaut.")
                } else {
                    @Suppress("DEPRECATION")
                    startActivityForResult(rm.createRequestRoleIntent(RoleManager.ROLE_BROWSER), REQ_ROLE)
                }
                return
            }
        }
        try {
            startActivity(Intent(SysSettings.ACTION_MANAGE_DEFAULT_APPS_SETTINGS))
        } catch (_: Exception) {
            startActivity(Intent(SysSettings.ACTION_SETTINGS))
        }
    }

    // ------------------------------------------------------------------ page Nouvel onglet

    private fun newTabHtml(): String {
        val template = try {
            assets.open("newtab.html").bufferedReader().use { it.readText() }
        } catch (_: Exception) {
            return "<html><body style='font-family:sans-serif;padding:24px'><h2>RustNgo</h2></body></html>"
        }
        val (action, name) = when (settings.searchEngine) {
            "duckduckgo" -> "https://duckduckgo.com/" to "DuckDuckGo"
            "qwant" -> "https://www.qwant.com/" to "Qwant"
            "bing" -> "https://www.bing.com/search" to "Bing"
            "ecosia" -> "https://www.ecosia.org/search" to "Ecosia"
            "brave" -> "https://search.brave.com/search" to "Brave Search"
            else -> "https://www.google.com/search" to "Google"
        }
        val top = JSONArray()
        for ((u, h) in store.topSites(8)) top.put(JSONObject().put("u", u).put("t", h))
        val favs = JSONArray()
        for (b in store.bookmarks.take(16)) favs.put(JSONObject().put("u", b.url).put("t", b.title))
        val data = JSONObject().put("top", top).put("favs", favs).toString().replace("</", "<\\/")
        return template.replace("__ACTION__", action).replace("__ENGINE__", name).replace("__DATA__", data)
    }

    /** Outil « Vols pas chers » : page partagée avec la version Windows, avec la liste des aéroports. */
    private fun volsHtml(): String {
        return try {
            val page = assets.open("vols.html").bufferedReader().use { it.readText() }
            val airports = assets.open("airports.json").bufferedReader().use { it.readText() }.replace("</", "<\\/")
            val bytes = ByteArray(16).also { java.security.SecureRandom().nextBytes(it) }
            volsNonce = bytes.joinToString("") { "%02x".format(it) }
            page.replace("__NONCE__", volsNonce).replace("__AIRPORTS__", airports)
        } catch (_: Exception) {
            "<html><body style='font-family:sans-serif;padding:24px'><h2>Vols pas chers</h2><p>Page indisponible.</p></body></html>"
        }
    }

    // ------------------------------------------------------------------ page Vols (prix Travelpayouts)

    private fun stopVolsListener(t: Tab) {
        if (!t.volsListener) return
        t.volsListener = false
        t.volsReply = null
        t.webView?.let { wv ->
            try {
                WebViewCompat.removeWebMessageListener(wv, "RustNgoVols")
            } catch (_: Exception) {
            }
        }
    }

    private fun volsSend(t: Tab, o: JSONObject) {
        if (t.url != VOLS) return
        try {
            t.volsReply?.postMessage(o.toString())
        } catch (_: Exception) {
        }
    }

    /** Message de la page Vols : accepté seulement depuis cette page, avec le jeton de la session. */
    private fun onVolsMessage(t: Tab, msg: String, reply: JavaScriptReplyProxy) {
        if (t.url != VOLS || msg.length > 64 * 1024) return
        val m = try { JSONObject(msg) } catch (_: Exception) { return }
        if (volsNonce.isEmpty() || m.optString("n") != volsNonce) return
        t.volsReply = reply
        val rid = m.optLong("id")
        fun ok() = JSONObject().put("id", rid).put("ok", true)
        fun err(e: String) = JSONObject().put("id", rid).put("ok", false).put("error", e)
        when (m.optString("op")) {
            "config" -> volsSend(t, ok().put("config", vols.public()))
            "setToken" -> {
                val token = m.optString("token").trim()
                val marker = m.optString("marker").trim()
                if (!Core.nVolsValidToken(token)) return volsSend(t, err("Cette clé n'a pas le bon format : une suite de lettres et de chiffres (32 en général), copiée depuis Travelpayouts."))
                if (!Core.nVolsValidMarker(marker)) return volsSend(t, err("L'identifiant partenaire ne contient que des chiffres."))
                Thread {
                    val r = Net.get(Core.nVolsTokenCheckUrl(), mapOf("X-Access-Token" to token))
                    ui.post {
                        if (r.status == 401 || r.status == 403) {
                            volsSend(t, err("Travelpayouts refuse cette clé. Recopiez-la depuis votre profil (onglet « API token »)."))
                        } else {
                            vols.setToken(token)
                            vols.marker = marker
                            val warn: Any = if (r.status == 0) "Clé enregistrée, mais pas encore vérifiée : la connexion à Travelpayouts a échoué." else JSONObject.NULL
                            volsSend(t, ok().put("warning", warn).put("config", vols.public()))
                        }
                    }
                }.start()
            }
            "forgetToken" -> {
                vols.setToken("")
                volsSend(t, ok().put("config", vols.public()))
            }
            "api" -> {
                val token = vols.token
                if (token.isEmpty()) return volsSend(t, err("notoken"))
                val url = Core.nVolsApiUrl(m.optString("path"), (m.optJSONObject("params") ?: JSONObject()).toString())
                if (url.startsWith("ERR:")) return volsSend(t, err(url.substring(4)))
                Thread {
                    val r = Net.get(url, mapOf("X-Access-Token" to token))
                    ui.post {
                        val o = JSONObject().put("id", rid).put("ok", r.status == 200).put("status", r.status)
                        if (r.error != null) o.put("error", r.error) else o.put("body", r.body)
                        volsSend(t, o)
                    }
                }.start()
            }
            "saveAlerts" -> {
                vols.alerts = Core.nVolsSanitize((m.optJSONArray("alerts") ?: JSONArray()).toString())
                volsSend(t, ok().put("config", vols.public()))
            }
            "checkAlerts" -> {
                if (volsChecking || vols.alertCount() == 0 || vols.token.isEmpty()) return volsSend(t, ok().put("config", vols.public()).put("messages", JSONArray()))
                startVolsCheck(t, rid)
            }
            "open" -> {
                val url = m.optString("url")
                if (Core.nVolsSafeOpen(url)) openTab(url, t.private, true)
            }
        }
    }

    /** Vérifie les alertes de prix (toutes les 6 heures au retour dans l'appli, ou à la demande). */
    private fun startVolsCheck(replyTab: Tab?, rid: Long) {
        val reqs = try { JSONArray(Core.nVolsRequests(vols.alerts)) } catch (_: Exception) { JSONArray() }
        if (reqs.length() == 0 || vols.token.isEmpty()) return
        volsChecking = true
        val token = vols.token
        Thread {
            val results = JSONArray()
            for (i in 0 until reqs.length()) {
                val pair = reqs.optJSONArray(i) ?: continue
                val r = Net.get(pair.optString(1), mapOf("X-Access-Token" to token))
                results.put(JSONArray().put(pair.optString(0)).put(if (r.status == 200) r.body else JSONObject.NULL))
            }
            ui.post {
                volsChecking = false
                val now = System.currentTimeMillis()
                val res = try { JSONObject(Core.nVolsApply(vols.alerts, results.toString(), now)) } catch (_: Exception) { return@post }
                vols.alerts = (res.optJSONArray("alerts") ?: JSONArray()).toString()
                vols.checked = now
                val msgs = res.optJSONArray("messages") ?: JSONArray()
                val onPage = current()?.url == VOLS
                if (!res.isNull("notice") && !onPage) Toast.makeText(this, res.optString("notice"), Toast.LENGTH_LONG).show()
                val ev = JSONObject().put("event", "alerts").put("config", vols.public()).put("messages", msgs)
                for (o in tabs) if (o.url == VOLS) volsSend(o, ev)
                if (replyTab != null) volsSend(replyTab, JSONObject().put("id", rid).put("ok", true).put("config", vols.public()).put("messages", msgs))
            }
        }.start()
    }

    // ------------------------------------------------------------------ utilitaires

    private fun dp(v: Int) = (v * resources.displayMetrics.density).toInt()

    private fun toast(s: String) = Toast.makeText(this, s, Toast.LENGTH_SHORT).show()

    private fun hideKeyboard() {
        (getSystemService(INPUT_METHOD_SERVICE) as InputMethodManager).hideSoftInputFromWindow(address.windowToken, 0)
    }
}
