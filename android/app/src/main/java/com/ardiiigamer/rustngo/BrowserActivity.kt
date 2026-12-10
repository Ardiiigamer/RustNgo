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
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import java.util.Locale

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
    /** page traduite en français (texte de la page) */
    var translated = false
    var trGen = 0
    /** script des aides de la page (mode sombre, chapitres) et réglages avec lesquels il a été posé */
    var pageScript: ScriptHandler? = null
    var pageCfg = ""
    /** reprise de lecture : position à retrouver une fois la page chargée */
    var resumeUrl = ""
    var resumeFrac = -1.0
    /** mode lecture affiché */
    var reader = false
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
    private lateinit var reading: Reading
    private lateinit var sync: SyncStore
    private lateinit var later: LaterStore
    /** voix d'Android pour la lecture à voix haute (créée à la première lecture) */
    private var tts: TextToSpeech? = null
    private var ttsReady = false
    private var ttsTab: Tab? = null
    private var ttsPending: (() -> Unit)? = null
    @Volatile private var syncBusy = false
    /** jetons de session des scripts de page (aides, sous-titres) */
    private val pageNonce = randomHex()
    private val trNonce = randomHex()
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
        I18n.init(this)
        store = Store(this)
        vols = VolsStore(this)
        reading = Reading(this)
        sync = SyncStore(this)
        later = LaterStore(this)
        BlockStats.init(this)
        setContentView(R.layout.activity_browser)
        I18n.translateViews(window.decorView)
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
        applyLanguage()
        refreshEarlyScripts()
        refreshPageScripts()
        refreshUi()
        maybeCheckUpdate()
        // synchronisation discrète avec le PC (au plus tous les quarts d'heure)
        if (sync.paired && System.currentTimeMillis() - sync.lastTry > 15 * 60_000L) runSync(true)
        if (!volsChecking && vols.due(System.currentTimeMillis())) startVolsCheck(null, 0)
    }

    /** Langue changée dans les réglages : barre, menus et pages internes (Nouvel onglet, Vols) suivent. */
    private fun applyLanguage() {
        val before = I18n.lang
        I18n.init(this)
        if (I18n.lang == before) return
        I18n.translateViews(window.decorView)
        for (t in tabs) if (t.url == NEWTAB || t.url == VOLS) load(t, t.url)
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
        BlockStats.save()
        try {
            CookieManager.getInstance().flush()
        } catch (_: Exception) {
        }
    }

    override fun onDestroy() {
        tts?.shutdown()
        tts = null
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
            toast(T("Navigation privée indisponible : mets à jour « Android System WebView » depuis le Play Store."))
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
            toast(T("Navigation privée indisponible : mets à jour « Android System WebView » depuis le Play Store."))
            return
        }
        destroyWebView(t)
        t.private = !t.private
        if (!t.private && tabs.none { it.private }) deletePrivateProfile()
        select(active)
        toast(if (t.private) T("Onglet en navigation privée : rien ne sera gardé.") else T("Navigation privée terminée pour cet onglet."))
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
        if (startScriptSupported && WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) {
            try {
                // aides de la page (mode sombre, chapitres de scans) : même script que sous Windows
                WebViewCompat.addWebMessageListener(wv, "RustNgoPage", setOf("*")) { _, message, _, isMainFrame, _ ->
                    if (isMainFrame) onPageMessage(t, message.data ?: "")
                }
                t.pageCfg = pageCfg()
                t.pageScript = WebViewCompat.addDocumentStartJavaScript(wv, Core.nPageScript(pageNonce, t.pageCfg), setOf("*"))
                // sous-titres des vidéos traduits (réglage)
                if (settings.subsFr) {
                    WebViewCompat.addWebMessageListener(wv, "RustNgoTr", setOf("*")) { _, message, _, isMainFrame, reply ->
                        if (isMainFrame) onTrMessage(t, message.data ?: "", reply)
                    }
                    WebViewCompat.addDocumentStartJavaScript(wv, Core.nSubsScript(trNonce), setOf("*"))
                }
            } catch (_: Exception) {
            }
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
            BlockStats.add(false, if (t.private) "" else req.url.host ?: "")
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
                            BlockStats.add(true, if (t.private) "" else req.url.host ?: "")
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
        t.reader = false
        if (ttsTab === t) stopVoice()
        if (t.translated) {
            t.translated = false
            t.trGen++
        }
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
        if (t.resumeFrac >= 0 && url.substringBefore('#') == t.resumeUrl.substringBefore('#')) {
            val f = t.resumeFrac
            t.resumeFrac = -1.0
            // les images arrivent peu à peu : on recale la position plusieurs fois
            val js = "(function(){var e=document.scrollingElement||document.documentElement;e.scrollTo(0,$f*(e.scrollHeight-innerHeight));})()"
            for (d in longArrayOf(300, 1500, 3500, 7000)) ui.postDelayed({ if (t.webView === view && view.url == url) view.evaluateJavascript(js, null) }, d)
        }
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
                BlockStats.add(true, "")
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
            BlockStats.add(true, if (t.private) "" else Core.nHost(url))
            refreshUi()
            toast(T("Fenêtre publicitaire bloquée"))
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
            if (fallback != null) current()?.let { load(it, Uri.decode(fallback)) } else toast(T("Aucune appli ne peut ouvrir ce lien."))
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
            toast(if (added) T("Ajouté aux favoris") else T("Retiré des favoris"))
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
        if (t != null && t.reader) {
            closeReader(t)
            return
        }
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
        address.hint = if (t.private) T("Navigation privée : rien n'est gardé") else T(getString(R.string.address_hint))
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
        val high = (0 until t.security.length()).map { t.security.getJSONObject(it) }.filter { it.optInt("level") >= 3 }.map { T(it.optString("title")) }
        if (high.isEmpty()) return null
        return T("⚠ Faille détectée sur $host : ${high.joinToString(" · ")}. Évite d'y saisir mot de passe ou carte bancaire.")
    }

    // ------------------------------------------------------------------ menus et fenêtres

    private fun showMenu(anchor: View) {
        val t = current() ?: return
        val m = PopupMenu(this, anchor)
        val items = listOf(
            1 to T("Nouvel onglet"),
            2 to T("Nouvel onglet privé"),
            13 to T("✈ Vols pas chers"),
            14 to if (t.translated) T("Afficher la page d'origine") else T("Traduire la page en français"),
            15 to T("Mes lectures (scans)"),
            16 to T("Synchroniser avec le PC"),
            17 to if (t.reader) T("Quitter le mode lecture") else T("Mode lecture"),
            18 to T("Écouter la page"),
            19 to T("À lire plus tard"),
            3 to if (t.private) T("Quitter la navigation privée") else T("Passer cet onglet en privé"),
            4 to T("Actualiser"),
            5 to T("Page suivante"),
            6 to T("Favoris"),
            7 to T("Historique"),
            8 to T("Téléchargements"),
            9 to T("Partager la page"),
            10 to if (t.desktop) T("Version mobile du site") else T("Version pour ordinateur"),
            11 to T("Navigateur par défaut"),
            12 to T("Réglages"),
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
                14 -> translatePage(t)
                15 -> showReading()
                16 -> showSync()
                17 -> if (t.reader) closeReader(t) else openReader(t, "read")
                18 -> openReader(t, "speak")
                19 -> showLater()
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
                    text = (if (t.private) T("Privé · ") else "") + t.title.ifBlank { if (t.url == NEWTAB) T("Nouvel onglet") else if (t.url == VOLS) T("Vols pas chers") else t.url }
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
                    contentDescription = T("Fermer l'onglet")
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
            .setPositiveButton(T("Nouvel onglet")) { _, _ -> openTab(NEWTAB, false, true) }
            .setNeutralButton(T("Onglet privé")) { _, _ -> openTab(NEWTAB, true, true) }
            .create()
        dialog.show()
    }

    private fun showEntries(title: String, list: List<Entry>, onDelete: (Entry) -> Unit, extra: (AlertDialog.Builder) -> Unit = {}) {
        if (list.isEmpty()) {
            AlertDialog.Builder(this).setTitle(title).setMessage(T("Rien pour le moment.")).setPositiveButton("OK", null).also(extra).show()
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
            .setNegativeButton(T("Fermer"), null)
        extra(b)
        val d = b.show()
        d.listView?.setOnItemLongClickListener { _, _, pos, _ ->
            AlertDialog.Builder(this).setMessage("Supprimer « ${list[pos].title.ifBlank { list[pos].url }} » ?")
                .setPositiveButton(T("Supprimer")) { _, _ ->
                    onDelete(list[pos])
                    d.dismiss()
                }.setNegativeButton(T("Annuler"), null).show()
            true
        }
    }

    private fun showBookmarks() = showEntries(T("Favoris"), store.bookmarks.toList(), { store.removeBookmark(it); refreshUi() })

    private fun showHistory() = showEntries(T("Historique"), store.history.asReversed().take(300), { store.removeHistory(it) }) { b ->
        b.setNeutralButton(T("Tout effacer")) { _, _ ->
            AlertDialog.Builder(this).setMessage(T("Effacer tout l'historique ?"))
                .setPositiveButton(T("Effacer")) { _, _ -> store.clearHistory(); toast(T("Historique effacé")) }
                .setNegativeButton(T("Annuler"), null).show()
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

        text(T("${t.blocked.get()} élément(s) bloqué(s) sur cette page"), 17f, bold = true)
        if (t.url.startsWith("http")) {
            val sw = Switch(this).apply {
                text = T("Bloqueur actif sur $host")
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
            if (!settings.adblock) text(T("Le bloqueur est coupé partout (Réglages)."), 12f, R.color.muted)
        }
        if (t.url.startsWith("http") && settings.securityChecks) {
            val level = securityLevel(t)
            val (verdict, color) = when {
                t.secUrl != t.url -> T("Analyse en cours…") to R.color.muted
                level >= 3 -> T("Failles importantes détectées") to R.color.danger
                level >= 1 -> T("Points faibles détectés") to R.color.warn
                else -> T("Aucune faille visible") to R.color.ok
            }
            text(T("Sécurité du site"), 13f, R.color.muted, bold = true, top = 18)
            text(verdict, 16f, color, bold = true, top = 4)
            for (i in 0 until t.security.length()) {
                val f = t.security.getJSONObject(i)
                text("[${f.optString("name")}] ${T(f.optString("title"))}", 14f, bold = true, top = 10)
                text(T(f.optString("detail")), 13f, R.color.muted)
            }
            text(T("Analyse passive : rien n'est envoyé au site."), 12f, R.color.muted, top = 10)
        }
        text(T("Listes de filtres : ${settings.listsStatus.ifBlank { "chargement…" }}"), 12f, R.color.muted, top = 18)
        val b = AlertDialog.Builder(this)
            .setView(ScrollView(this).apply { addView(box) })
            .setPositiveButton(T("Fermer"), null)
            .setNeutralButton(T("Mettre à jour les listes")) { _, _ ->
                toast(T("Mise à jour des listes…"))
                Filters.updateAsync(settings) { toast(T("Listes à jour : ${settings.listsStatus}")); refreshUi() }
            }
        if (securityLevel(t) >= 3 && t.url.startsWith("http")) {
            b.setNegativeButton(T("Ne plus avertir ici")) { _, _ ->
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
                T("Ouvrir dans un nouvel onglet") to { openTab(url, t.private, activate = false); toast(T("Ouvert dans un nouvel onglet")) },
                T("Ouvrir dans un onglet privé") to { openTab(url, true, activate = true) },
                T("Copier le lien") to { copy(url) },
                T("Partager le lien") to { share(url, "") },
            )
            WebView.HitTestResult.IMAGE_TYPE, WebView.HitTestResult.SRC_IMAGE_ANCHOR_TYPE -> listOf(
                T("Ouvrir l'image dans un nouvel onglet") to { openTab(url, t.private, activate = true) },
                T("Télécharger l'image") to { download(t, url, wv.settings.userAgentString, null, null) },
                T("Copier l'adresse de l'image") to { copy(url) },
            )
            else -> return false
        }
        AlertDialog.Builder(this).setTitle(url).setItems(options.map { it.first }.toTypedArray()) { _, i -> options[i].second() }.show()
        return true
    }

    // ------------------------------------------------------------------ téléchargements, partage, défaut

    private fun download(t: Tab, url: String, agent: String?, disposition: String?, mime: String?) {
        if (!url.startsWith("http")) {
            toast(T("Ce type de téléchargement n'est pas encore pris en charge."))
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
                toast(T("Téléchargement de $name…"))
            } catch (e: Exception) {
                toast(T("Téléchargement impossible : ${e.message}"))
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
            else toast(T("Sans accès au stockage, le fichier ne peut pas être enregistré."))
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
            toast(T("Ouvre l'appli Fichiers, dossier Téléchargements."))
        }
    }

    private fun share(url: String, title: String) {
        if (!url.startsWith("http")) return
        val i = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, url)
        if (title.isNotBlank()) i.putExtra(Intent.EXTRA_SUBJECT, title)
        startActivity(Intent.createChooser(i, T("Partager")))
    }

    private fun copy(text: String) {
        (getSystemService(CLIPBOARD_SERVICE) as ClipboardManager).setPrimaryClip(ClipData.newPlainText("lien", text))
        toast(T("Lien copié"))
    }

    /** Android ne laisse aucune appli se désigner seule : on ouvre le choix du système. */
    private fun askDefaultBrowser() {
        if (Build.VERSION.SDK_INT >= 29) {
            val rm = getSystemService(RoleManager::class.java)
            if (rm != null && rm.isRoleAvailable(RoleManager.ROLE_BROWSER)) {
                if (rm.isRoleHeld(RoleManager.ROLE_BROWSER)) {
                    toast(T("RustNgo est déjà ton navigateur par défaut."))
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
        return Core.nI18nPage(template.replace("__ACTION__", action).replace("__ENGINE__", name).replace("__DATA__", data))
    }

    /** Outil « Vols pas chers » : page partagée avec la version Windows, avec la liste des aéroports. */
    private fun volsHtml(): String {
        return try {
            val page = assets.open("vols.html").bufferedReader().use { it.readText() }
            val airports = assets.open("airports.json").bufferedReader().use { it.readText() }.replace("</", "<\\/")
            val bytes = ByteArray(16).also { java.security.SecureRandom().nextBytes(it) }
            volsNonce = bytes.joinToString("") { "%02x".format(it) }
            Core.nI18nPage(page.replace("__NONCE__", volsNonce).replace("__AIRPORTS__", airports))
        } catch (_: Exception) {
            "<html><body style='font-family:sans-serif;padding:24px'><h2>${T("Vols pas chers")}</h2><p>${T("Page indisponible.")}</p></body></html>"
        }
    }

    // ------------------------------------------------------------------ aides des pages, traduction, lectures

    private fun randomHex(): String = ByteArray(16).also { java.security.SecureRandom().nextBytes(it) }.joinToString("") { "%02x".format(it) }

    /** Réglages donnés au script des pages (le mode « comme le téléphone » suit le thème du téléphone). */
    private fun pageCfg(): String {
        val night = (resources.configuration.uiMode and android.content.res.Configuration.UI_MODE_NIGHT_MASK) == android.content.res.Configuration.UI_MODE_NIGHT_YES
        val mode = when (settings.darkMode) {
            "on" -> "on"
            "auto" -> if (night) "on" else "off"
            else -> "off"
        }
        return JSONObject().put("gestures", false).put("sb", false).put("lang", I18n.lang)
            .put("dark", JSONObject().put("mode", mode).put("on", JSONArray()).put("off", JSONArray())).toString()
    }

    /** Réglage changé (mode sombre, thème du téléphone) : le script des pages suivantes est mis à jour. */
    private fun refreshPageScripts() {
        if (!startScriptSupported) return
        val cfg = pageCfg()
        for (t in tabs) {
            val wv = t.webView ?: continue
            if (t.pageScript == null || t.pageCfg == cfg) continue
            try {
                t.pageScript?.remove()
                t.pageCfg = cfg
                t.pageScript = WebViewCompat.addDocumentStartJavaScript(wv, Core.nPageScript(pageNonce, cfg), setOf("*"))
                wv.evaluateJavascript("window.__rngPage&&window.__rngPage.cfg&&window.__rngPage.cfg($cfg)", null)
            } catch (_: Exception) {
            }
        }
    }

    /** Messages du script des pages : chapitre de scan ouvert, position de lecture. */
    private fun onPageMessage(t: Tab, data: String) {
        if (data.length > 64 * 1024) return
        val m = try { JSONObject(data) } catch (_: Exception) { return }
        if (m.optString("n") != pageNonce) return
        when (m.optString("op")) {
            // mode lecture et voix (aussi en navigation privée : rien n'est gardé)
            "reader" -> if (!m.optBoolean("on", true)) closeReader(t)
            "readerPrefs" -> m.optJSONObject("prefs")?.let { settings.readerPrefs = it.toString().take(2000) }
            "say" -> say(t, m.optLong("i"), m.optString("text").take(20_000), m.optString("lang"), m.optDouble("rate", 1.0))
            "sayStop" -> if (ttsTab === t) stopVoice()
            "speakFail" -> toast(T("Aucune voix de synthèse sur ce téléphone : installe « Synthèse vocale Google » depuis le Play Store."))
            "laterSave" -> when {
                t.private -> toast(T("En navigation privée, rien n'est gardé sur le téléphone"))
                later.add(m.optJSONObject("article")?.toString() ?: "") -> toast(T("Article gardé : menu ⋮ › À lire plus tard, même sans connexion"))
                else -> toast(T("Pas d'article à garder sur cette page"))
            }
        }
        if (t.private) return
        when (m.optString("op")) {
            "chapter" -> reading.chapter(m.optString("series"), m.optString("name"), m.optDouble("num", 0.0), m.optString("url"), t.title.ifBlank { m.optString("name") })
            "progress" -> reading.progress(m.optString("series"), m.optString("url"), m.optDouble("frac", 0.0))
        }
    }

    /** Sous-titres : demandes de traduction du script des vidéos (même format que sous Windows). */
    private fun onTrMessage(t: Tab, data: String, reply: JavaScriptReplyProxy) {
        if (data.length > 4 * 1024 * 1024 || !settings.subsFr) return
        val m = try { JSONObject(data) } catch (_: Exception) { return }
        if (m.optString("n") != trNonce) return
        val rid = m.optLong("id")
        fun send(body: String) {
            ui.post {
                try {
                    reply.postMessage(body)
                } catch (_: Exception) {
                }
            }
        }
        val head = "{\"rng\":\"tr\",\"id\":$rid,"
        when (m.optString("op")) {
            "texts" -> {
                val arr = m.optJSONArray("texts") ?: return
                val texts = (0 until minOf(arr.length(), 400)).map { arr.optString(it).take(3000) }
                val spoken = m.optBoolean("spoken", true)
                Thread {
                    val (out, lang) = Translator.translate(texts, spoken)
                    send(head + "\"ok\":true,\"out\":" + JSONArray(out.map { it ?: JSONObject.NULL }) + ",\"lang\":" + JSONObject.quote(lang) + "}")
                }.start()
            }
            "file" -> {
                val text = m.optString("text")
                if (text.length > 3_000_000) return send(head + "\"ok\":false,\"error\":" + JSONObject.quote(T("fichier trop grand")) + "}")
                Thread {
                    val fr = Translator.translateFile(text)
                    send(if (fr == null) head + "\"ok\":false,\"error\":" + JSONObject.quote(T("déjà en français ou traduction indisponible")) + "}" else head + "\"ok\":true,\"text\":" + JSONObject.quote(fr) + "}")
                }.start()
            }
        }
    }

    /** Traduit le texte de la page en français, lot par lot (et ce qui s'ajoute en défilant). Un second appui remet l'original. */
    private fun translatePage(t: Tab) {
        val wv = t.webView ?: return
        if (!t.url.startsWith("http")) {
            toast(T("Rien à traduire sur cette page"))
            return
        }
        if (t.translated) {
            t.translated = false
            t.trGen++
            wv.evaluateJavascript("window.__rngPageTr&&window.__rngPageTr.toggle(false)", null)
            toast(T("Page d'origine"))
            return
        }
        t.translated = true
        val gen = ++t.trGen
        toast(T("Traduction de la page…"))
        wv.evaluateJavascript(Core.nPageTrScript() + ";window.__rngPageTr.toggle(true);", null)
        pageTrStep(t, gen, 0)
    }

    private fun pageTrStep(t: Tab, gen: Int, idle: Int) {
        val wv = t.webView ?: return
        if (!t.translated || gen != t.trGen) return
        wv.evaluateJavascript("window.__rngPageTr?JSON.stringify(window.__rngPageTr.collect()):'null'") { res ->
            val inner = try { org.json.JSONTokener(res ?: "").nextValue() as? String } catch (_: Exception) { null }
            val o = inner?.let { try { JSONObject(it) } catch (_: Exception) { null } }
            if (o == null) {
                // rien de nouveau : on revient voir de temps en temps (contenu ajouté en défilant)
                if (idle < 60) ui.postDelayed({ pageTrStep(t, gen, idle + 1) }, 3000)
                return@evaluateJavascript
            }
            val id = o.optInt("id")
            val arr = o.optJSONArray("texts") ?: JSONArray()
            val texts = (0 until arr.length()).map { arr.optString(it) }
            Thread {
                val (out, lang) = Translator.translate(texts, false)
                ui.post {
                    if (!t.translated || gen != t.trGen) return@post
                    if (out.none { it != null } && lang.isEmpty()) toast(T("Traduction indisponible pour l'instant (connexion ?)"))
                    t.webView?.evaluateJavascript("window.__rngPageTr&&window.__rngPageTr.apply($id," + JSONArray(out.map { it ?: JSONObject.NULL }) + ")", null)
                    pageTrStep(t, gen, 0)
                }
            }.start()
        }
    }

    /** Séries de scans en cours : reprendre au chapitre et à l'endroit où tu t'étais arrêté. */
    private fun showReading() {
        val list = reading.items.toList()
        if (list.isEmpty()) {
            AlertDialog.Builder(this).setTitle(T("Mes lectures"))
                .setMessage(T("Les séries de scans que tu lis apparaîtront ici, avec le chapitre et l'endroit où tu t'es arrêté."))
                .setPositiveButton("OK", null).show()
            return
        }
        val labels = list.map { r ->
            val chap = if (r.num > 0) " — chapitre " + (if (r.num % 1.0 == 0.0) r.num.toLong().toString() else r.num.toString()) else ""
            val pct = if (r.frac > 0.02) " (" + (r.frac * 100).toInt() + " %)" else ""
            r.name.ifBlank { r.title.ifBlank { Core.nHost(r.url) } } + chap + pct
        }.toTypedArray()
        AlertDialog.Builder(this).setTitle(T("Mes lectures"))
            .setItems(labels) { _, i ->
                val r = list[i]
                openTab(r.url, false, true)
                current()?.let { t ->
                    t.resumeUrl = r.url
                    t.resumeFrac = r.frac
                }
            }
            .setNeutralButton(T("Retirer une série")) { _, _ ->
                AlertDialog.Builder(this).setTitle(T("Retirer de mes lectures"))
                    .setItems(labels) { _, i -> reading.remove(list[i].series) }
                    .setNegativeButton(T("Annuler"), null).show()
            }
            .setNegativeButton(T("Fermer"), null).show()
    }

    // ------------------------------------------------------------------ mode lecture et lecture à voix haute

    /** « read » : l'article seul, mis en page ; « speak » : le lit aussi à voix haute (ou le texte sélectionné). */
    private fun openReader(t: Tab, mode: String) {
        val wv = t.webView ?: return
        if (!t.url.startsWith("http")) {
            toast(T("Pas d'article sur cette page"))
            return
        }
        if (t.pageScript == null) {
            toast(T("Mode lecture indisponible : mets à jour « Android System WebView »"))
            return
        }
        wv.evaluateJavascript(Core.nArticleScript(pageNonce, mode, settings.readerPrefs)) { res ->
            if (res == "false") toast(T("Pas d'article à mettre en forme sur cette page"))
            wv.evaluateJavascript("!!(window.__rngArticle&&window.__rngArticle.isOpen())") { open -> t.reader = open == "true" }
        }
    }

    private fun closeReader(t: Tab) {
        t.reader = false
        if (ttsTab === t) stopVoice()
        t.webView?.evaluateJavascript("window.__rngArticle&&window.__rngArticle.close()", null)
    }

    private fun stopVoice() {
        ttsPending = null
        try {
            tts?.stop()
        } catch (_: Exception) {
        }
        ttsTab = null
    }

    /** Lit un paragraphe ; la page passe au suivant quand la voix a fini. */
    private fun say(t: Tab, i: Long, text: String, lang: String, rate: Double) {
        ttsTab = t
        val go = go@{
            val e = tts ?: return@go
            var loc = if (lang.length == 2) Locale(lang) else I18n.locale()
            if (e.isLanguageAvailable(loc) < TextToSpeech.LANG_AVAILABLE) loc = I18n.locale()
            e.language = loc
            e.setSpeechRate(rate.toFloat().coerceIn(0.5f, 2.5f))
            e.speak(text, TextToSpeech.QUEUE_FLUSH, null, "rng-$i")
            Unit
        }
        if (tts == null) {
            ttsPending = go
            tts = TextToSpeech(this) { status ->
                ui.post {
                    if (status != TextToSpeech.SUCCESS) {
                        tts = null
                        toast(T("Aucune voix de synthèse sur ce téléphone : installe « Synthèse vocale Google » depuis le Play Store."))
                        ttsTab?.webView?.evaluateJavascript("window.__rngArticle&&window.__rngArticle.stop()", null)
                        ttsTab = null
                        return@post
                    }
                    ttsReady = true
                    tts?.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
                        override fun onStart(id: String?) {}
                        override fun onDone(id: String?) {
                            val n = id?.removePrefix("rng-")?.toLongOrNull() ?: return
                            ui.post { ttsTab?.webView?.evaluateJavascript("window.__rngArticle&&window.__rngArticle.said($n)", null) }
                        }
                        @Deprecated("Remplacé par onError(String, Int)")
                        override fun onError(id: String?) = onDone(id)
                    })
                    ttsPending?.invoke()
                    ttsPending = null
                }
            }
        } else if (ttsReady) {
            go()
        } else {
            ttsPending = go
        }
    }

    /** Articles gardés pour plus tard : lus hors ligne, dans une page sans script. */
    private fun showLater() {
        val list = later.items.toList()
        if (list.isEmpty()) {
            alert(T("À lire plus tard"), T("Ouvre un article en « Mode lecture » (menu ⋮), puis touche « Lire plus tard » : son texte est gardé sur le téléphone et se lit même sans connexion."))
            return
        }
        val labels = list.map { x -> (if (x.read) "" else "• ") + x.title.ifBlank { x.url } + "  —  " + x.site + " · " + maxOf(1, x.words / 230) + " min" }.toTypedArray()
        AlertDialog.Builder(this).setTitle(T("À lire plus tard"))
            .setItems(labels) { _, i ->
                val x = list[i]
                val html = later.html(x.id)
                if (html == null) {
                    toast(T("Cet article n'est plus sur le téléphone"))
                    later.remove(x.id)
                } else {
                    later.markRead(x.id)
                    showArticle(html)
                }
            }
            .setNeutralButton(T("Retirer un article")) { _, _ ->
                AlertDialog.Builder(this).setTitle(T("Retirer de la liste"))
                    .setItems(labels) { _, i -> later.remove(list[i].id); toast(T("Article retiré")) }
                    .setNegativeButton(T("Annuler"), null).show()
            }
            .setNegativeButton(T("Fermer"), null).show()
    }

    private fun showArticle(html: String) {
        val d = android.app.Dialog(this, android.R.style.Theme_DeviceDefault_NoActionBar)
        val v = WebView(this)
        v.settings.javaScriptEnabled = false
        v.settings.allowFileAccess = false
        v.settings.allowContentAccess = false
        // la page gardée ne mène nulle part : aucun lien ne s'ouvre ici
        v.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(view: WebView, req: WebResourceRequest) = true
        }
        v.loadDataWithBaseURL(null, html, "text/html", "utf-8", null)
        d.setContentView(v)
        d.setOnDismissListener { v.destroy() }
        d.show()
    }

    // ------------------------------------------------------------------ synchronisation avec le PC

    private fun agoText(ts: Long): String {
        val s = (System.currentTimeMillis() - ts) / 1000
        return when {
            s < 60 -> T("à l'instant")
            s < 3600 -> T("il y a {} min", s / 60)
            s < 86400 -> T("il y a {} h", s / 3600)
            else -> T("il y a {} j", s / 86400)
        }
    }

    private fun alert(title: String, msg: String) {
        if (isFinishing) return
        AlertDialog.Builder(this).setTitle(title).setMessage(msg).setPositiveButton("OK", null).show()
    }

    private fun waitBox(msg: String): AlertDialog =
        AlertDialog.Builder(this).setMessage(msg).setCancelable(false).show()

    private fun showSync() {
        if (!sync.paired) {
            AlertDialog.Builder(this).setTitle(T("Synchroniser avec le PC"))
                .setMessage(
                    T("Retrouve sur ton PC tes favoris, ton historique, tes lectures de scans et tes onglets ouverts, et inversement. ") +
                        T("Tout passe directement par ton Wi-Fi, chiffré : rien ne passe par Internet.\n\n") +
                        T("Sur le PC : RustNgo › Réglages › « Synchroniser avec le téléphone » : active la synchronisation, puis clique sur « Associer un téléphone ».")
                )
                .setPositiveButton(T("Associer ce téléphone")) { _, _ -> findPc() }
                .setNegativeButton(T("Annuler"), null).show()
            return
        }
        val last = if (sync.lastSync > 0) T("synchronisé ") + agoText(sync.lastSync) else T("pas encore synchronisé")
        val items = arrayOf(T("Synchroniser maintenant"), T("Onglets ouverts sur le PC"), T("Dissocier ce PC"))
        AlertDialog.Builder(this).setTitle("« ${sync.pcName} » — $last")
            .setItems(items) { _, i ->
                when (i) {
                    0 -> if (syncBusy) toast(T("Synchronisation déjà en cours…")) else runSync(false)
                    1 -> showPcTabs()
                    2 -> AlertDialog.Builder(this).setTitle("Dissocier « ${sync.pcName} » ?")
                        .setMessage(T("Ce téléphone ne se synchronisera plus avec ce PC. Tes favoris et ton historique restent sur le téléphone. Pense à le retirer aussi dans RustNgo sur le PC (panneau Téléphone)."))
                        .setPositiveButton(T("Dissocier")) { _, _ ->
                            sync.forget()
                            toast(T("PC dissocié"))
                        }
                        .setNegativeButton(T("Annuler"), null).show()
                }
            }
            .setNegativeButton(T("Fermer"), null).show()
    }

    /** Cherche RustNgo sur le Wi-Fi (le PC répond s'il a la synchronisation activée). */
    private fun findPc() {
        val wait = waitBox(T("Recherche de RustNgo sur le Wi-Fi…"))
        Thread {
            val found = try { JSONArray(Core.nSyncDiscover()) } catch (_: Exception) { JSONArray() }
            ui.post {
                wait.dismiss()
                if (isFinishing) return@post
                val list = (0 until found.length()).mapNotNull { found.optJSONObject(it) }
                if (list.isEmpty()) {
                    askPcAddress(T("RustNgo n'a pas été trouvé sur le Wi-Fi. Vérifie que le téléphone et le PC sont sur le même réseau et que la synchronisation est activée sur le PC, ou tape l'adresse que le PC affiche :"))
                    return@post
                }
                val labels = list.map { it.optString("name") + "   " + it.optString("addr").substringBeforeLast(':') } + T("Taper l'adresse…")
                AlertDialog.Builder(this).setTitle(T("Choisis ton PC"))
                    .setItems(labels.toTypedArray()) { _, i ->
                        if (i < list.size) pairWith(list[i].optString("addr")) else askPcAddress(T("Adresse affichée par RustNgo sur le PC (panneau Téléphone) :"))
                    }
                    .setNegativeButton(T("Annuler"), null).show()
            }
        }.start()
    }

    private fun askPcAddress(msg: String) {
        val input = EditText(this).apply {
            hint = "192.168.1.20"
            setText(sync.addr.substringBeforeLast(':'))
            setSingleLine()
            inputType = android.text.InputType.TYPE_CLASS_TEXT or android.text.InputType.TYPE_TEXT_VARIATION_URI
        }
        val box = FrameLayout(this).apply {
            setPadding(dp(20), dp(4), dp(20), 0)
            addView(input)
        }
        AlertDialog.Builder(this).setTitle(T("Adresse du PC")).setMessage(msg).setView(box)
            .setPositiveButton(T("Associer")) { _, _ ->
                val a = input.text.toString().trim()
                if (a.isNotEmpty()) pairWith(a)
            }
            .setNegativeButton(T("Annuler"), null).show()
    }

    private fun pairWith(addr: String) {
        val wait = waitBox(T("Connexion au PC…"))
        Thread {
            val r = try { JSONObject(Core.nSyncPairStart(addr, sync.deviceId, sync.deviceName)) } catch (_: Exception) { JSONObject() }
            ui.post {
                wait.dismiss()
                if (isFinishing) return@post
                if (!r.optBoolean("ok")) {
                    alert(T("Association impossible"), T(r.optString("error", "Erreur inconnue")))
                    return@post
                }
                val h = r.optLong("h")
                val code = TextView(this).apply {
                    text = r.optString("code")
                    textSize = 34f
                    gravity = Gravity.CENTER
                    typeface = Typeface.MONOSPACE
                    letterSpacing = 0.12f
                    setPadding(0, dp(16), 0, dp(4))
                }
                AlertDialog.Builder(this).setTitle(T("Compare avec le code du PC"))
                    .setMessage(T("« ${r.optString("pcName")} » affiche un code. Il doit être exactement le même que celui-ci. S'il est différent, quelqu'un d'autre essaie de s'associer : choisis « Différent »."))
                    .setView(code).setCancelable(false)
                    .setPositiveButton(T("Identique")) { _, _ -> finishPair(h, true, addr, r) }
                    .setNegativeButton(T("Différent")) { _, _ -> finishPair(h, false, addr, r) }
                    .show()
            }
        }.start()
    }

    private fun finishPair(h: Long, ok: Boolean, addr: String, r: JSONObject) {
        val wait = if (ok) waitBox(T("Clique aussi sur « Accepter » sur le PC…")) else null
        Thread {
            val f = try { JSONObject(Core.nSyncPairFinish(h, ok)) } catch (_: Exception) { JSONObject() }
            ui.post {
                wait?.dismiss()
                if (isFinishing) return@post
                if (!ok) {
                    toast(T("Association annulée"))
                    return@post
                }
                val key = f.optString("key")
                if (!f.optBoolean("ok") || key.length != 64) {
                    alert(T("Association impossible"), T(f.optString("error", "Erreur inconnue")))
                    return@post
                }
                sync.key = key
                if (!sync.hasKey) {
                    alert(T("Association impossible"), T("La clé n'a pas pu être enregistrée dans le coffre-fort du téléphone."))
                    return@post
                }
                sync.pcName = r.optString("pcName")
                sync.addr = addr
                sync.lastSync = 0
                sync.pcId = r.optString("pcId")
                toast(T("Associé à « ${sync.pcName} »"))
                runSync(false)
            }
        }.start()
    }

    /** Ce que le téléphone envoie au PC (jamais les onglets privés). */
    private fun syncPayload(): String {
        val bm = JSONArray()
        for (e in store.bookmarks) bm.put(JSONObject().put("url", e.url).put("title", e.title).put("ts", e.ts))
        val histOn = settings.historyDays != 0
        val hist = JSONArray()
        if (histOn) {
            val from = if (sync.lastSync > 0) sync.lastSync - 60_000 else 0L
            for (e in store.history) if (e.ts >= from) hist.put(JSONObject().put("url", e.url).put("title", e.title).put("ts", e.ts))
        }
        val rd = JSONArray()
        for (r in reading.items) rd.put(JSONObject().put("series", r.series).put("name", r.name).put("num", r.num).put("url", r.url).put("title", r.title).put("frac", r.frac).put("ts", r.ts))
        val tb = JSONArray()
        for (t in tabs) if (!t.private && t.url.startsWith("http")) tb.put(JSONObject().put("url", t.url).put("title", t.title))
        return JSONObject().put("op", "sync").put("name", sync.deviceName).put("bookmarks", bm).put("historyOn", histOn).put("history", hist)
            .put("reading", rd).put("tabs", tb).toString()
    }

    private fun runSync(silent: Boolean) {
        if (syncBusy || !sync.paired) return
        val key = sync.key
        if (key == null) {
            if (!silent) alert(T("Synchronisation impossible"), T("La clé d'association est illisible : dissocie puis associe à nouveau ce téléphone."))
            return
        }
        syncBusy = true
        val started = System.currentTimeMillis()
        sync.lastTry = started
        val payload = syncPayload()
        val addr = sync.addr
        val id = sync.deviceId
        val pcId = sync.pcId
        if (!silent) toast(T("Synchronisation avec « ${sync.pcName} »…"))
        Thread {
            fun run(a: String) = try { JSONObject(Core.nSyncRun(a, id, key, payload)) } catch (_: Exception) { JSONObject() }
            var res = run(addr)
            var moved: String? = null
            if (res.optString("op") != "done" && res.optString("error").startsWith("Impossible de joindre")) {
                // le PC a peut-être changé d'adresse sur le Wi-Fi : on le cherche
                val found = try { JSONArray(Core.nSyncDiscover()) } catch (_: Exception) { JSONArray() }
                for (i in 0 until found.length()) {
                    val o = found.optJSONObject(i) ?: continue
                    if (o.optString("id") == pcId && o.optString("addr") != addr) moved = o.optString("addr")
                }
                moved?.let { res = run(it) }
            }
            ui.post {
                syncBusy = false
                if (res.optString("op") != "done") {
                    if (!silent) alert(T("Synchronisation impossible"), T(res.optString("error", "Erreur inconnue")))
                    return@post
                }
                moved?.let { sync.addr = it }
                val msg = applySync(res, started)
                if (!silent) toast(msg)
            }
        }.start()
    }

    /** Réponse du PC : favoris communs, historique et lectures du PC, onglets ouverts sur le PC. */
    private fun applySync(res: JSONObject, started: Long): String {
        val before = store.bookmarks.map { it.url }.toHashSet()
        val seen = HashSet<String>()
        val list = ArrayList<Entry>()
        val bmA = res.optJSONArray("bookmarks") ?: JSONArray()
        for (i in 0 until bmA.length()) {
            val o = bmA.optJSONObject(i) ?: continue
            val u = o.optString("url")
            if (u.startsWith("http") && seen.add(u)) list.add(Entry(u, o.optString("title"), o.optLong("ts")))
        }
        // favori ajouté pendant l'échange : gardé (il partira à la prochaine synchronisation)
        for (e in store.bookmarks) if (e.ts >= started && seen.add(e.url)) list.add(e)
        list.sortByDescending { it.ts }
        val added = list.count { it.url !in before }
        val removed = before.count { it !in seen }
        store.setBookmarks(list)
        var hist = 0
        if (settings.historyDays != 0 && res.optBoolean("historyOn")) {
            val a = res.optJSONArray("history") ?: JSONArray()
            hist = store.mergeHistory((0 until a.length()).mapNotNull { a.optJSONObject(it) }.map { Entry(it.optString("url"), it.optString("title"), it.optLong("ts")) }, settings.historyDays)
        }
        val ra = res.optJSONArray("reading") ?: JSONArray()
        reading.merge((0 until ra.length()).mapNotNull { ra.optJSONObject(it) }.map {
            Reading.Pos(it.optString("series"), it.optString("name"), it.optDouble("num", 0.0), it.optString("url"), it.optString("title"), it.optDouble("frac", 0.0), it.optLong("ts"))
        })
        sync.pcTabs = (res.optJSONArray("tabs") ?: JSONArray()).toString()
        sync.pcTabsTs = System.currentTimeMillis()
        res.optString("name").takeIf { it.isNotBlank() }?.let { sync.pcName = it }
        sync.lastSync = started
        refreshUi()
        return T("Synchronisé avec « ${sync.pcName} » — favoris +$added −$removed, historique +$hist")
    }

    private fun showPcTabs() {
        val a = try { JSONArray(sync.pcTabs) } catch (_: Exception) { JSONArray() }
        val list = (0 until a.length()).mapNotNull { a.optJSONObject(it) }.filter { it.optString("url").startsWith("http") }
        if (list.isEmpty()) {
            alert(T("Onglets du PC"), if (sync.pcTabsTs > 0) T("Aucun onglet ouvert sur le PC lors de la dernière synchronisation.") else T("Synchronise d'abord pour voir les onglets ouverts sur le PC."))
            return
        }
        AlertDialog.Builder(this).setTitle(T("Ouverts sur « ${sync.pcName} » (${agoText(sync.pcTabsTs)})"))
            .setItems(list.map { it.optString("title").ifBlank { it.optString("url") } }.toTypedArray()) { _, i -> openTab(list[i].optString("url"), false, true) }
            .setNegativeButton(T("Fermer"), null).show()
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
                val trs = m.optString("trs").trim()
                if (!Core.nVolsValidMarker(marker)) return volsSend(t, err(T("L'identifiant partenaire ne contient que des chiffres.")))
                if (!Core.nVolsValidMarker(trs)) return volsSend(t, err(T("Le numéro du projet ne contient que des chiffres.")))
                // clé laissée vide : on garde la clé enregistrée et on change seulement l'identifiant et le projet
                if (token.isEmpty() && vols.token.isNotEmpty()) {
                    vols.marker = marker
                    vols.trs = trs
                    return volsSend(t, ok().put("config", vols.public()))
                }
                if (!Core.nVolsValidToken(token)) return volsSend(t, err(T("Cette clé n'a pas le bon format : une suite de lettres et de chiffres (32 en général), copiée depuis Travelpayouts.")))
                Thread {
                    val r = Net.get(Core.nVolsTokenCheckUrl(), mapOf("X-Access-Token" to token))
                    ui.post {
                        if (r.status == 401 || r.status == 403) {
                            volsSend(t, err(T("Travelpayouts refuse cette clé. Recopiez-la depuis votre profil (onglet « API token »).")))
                        } else {
                            vols.setToken(token)
                            vols.marker = marker
                            vols.trs = trs
                            val warn: Any = if (r.status == 0) T("Clé enregistrée, mais pas encore vérifiée : la connexion à Travelpayouts a échoué.") else JSONObject.NULL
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
