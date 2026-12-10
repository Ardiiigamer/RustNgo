package com.ardiiigamer.rustngo

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.graphics.Typeface
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.webkit.CookieManager
import android.webkit.WebStorage
import android.webkit.WebView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.Switch
import android.widget.TextView
import android.widget.Toast

/** Réglages : construits dans le code, sans bibliothèque supplémentaire (appli plus légère). */
class SettingsActivity : Activity() {
    private lateinit var settings: Settings
    private lateinit var box: LinearLayout

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        settings = Settings(this)
        I18n.init(this)
        box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(20), dp(16), dp(20), dp(32))
        }
        val scroll = ScrollView(this).apply {
            setBackgroundColor(getColor(R.color.bg))
            addView(box)
        }
        setContentView(scroll)
        if (Build.VERSION.SDK_INT >= 30) {
            window.setDecorFitsSystemWindows(false)
            scroll.setOnApplyWindowInsetsListener { v, insets ->
                val b = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
                v.setPadding(b.left, b.top, b.right, b.bottom)
                insets
            }
        }
        build()
    }

    private fun build() {
        box.removeAllViews()
        title(T("Réglages"), 24f)

        section(T("Langue"))
        val langs = listOf("auto" to T("Comme le téléphone"), "fr" to "Français", "en" to "English", "zh" to "中文（简体）")
        action(T("Langue de l’interface"), langs.firstOrNull { it.first == settings.language }?.second ?: langs[0].second) {
            AlertDialog.Builder(this).setTitle(T("Langue de l’interface"))
                .setSingleChoiceItems(langs.map { it.second }.toTypedArray(), langs.indexOfFirst { it.first == settings.language }) { d, i ->
                    settings.language = langs[i].first
                    d.dismiss()
                    I18n.init(this)
                    build()
                }.show()
        }

        section(T("Bloqueur et vie privée"))
        toggle(T("Bloquer les pubs et les pisteurs"), T("Partout, sauf sur les sites que tu exclus."), settings.adblock) { settings.adblock = it }
        toggle(T("Masquer les bandeaux cookies"), T("Sans réponse de ta part, le site n'a pas ton accord pour te pister."), settings.cookieBanners) {
            settings.cookieBanners = it
            Filters.updateAsync(settings) {}
        }
        toggle(T("Bloquer les cookies tiers"), T("Empêche le pistage d'un site à l'autre (pour les nouveaux onglets)."), settings.blockThirdPartyCookies) { settings.blockThirdPartyCookies = it }
        toggle(T("Analyser la sécurité des sites"), T("Avertit en cas de faille visible. Analyse passive : rien n'est envoyé au site."), settings.securityChecks) { settings.securityChecks = it }
        val allowed = settings.allowlist.sorted()
        action(T("Sites exclus du bloqueur"), if (allowed.isEmpty()) T("Aucun") else allowed.joinToString(", ")) {
            if (allowed.isEmpty()) return@action
            AlertDialog.Builder(this).setTitle(T("Réactiver le bloqueur sur…"))
                .setItems(allowed.toTypedArray()) { _, i ->
                    settings.allowlist = settings.allowlist - allowed[i]
                    build()
                }.setNegativeButton(T("Fermer"), null).show()
        }
        action(T("Statistiques du bloqueur"), T("Ce qui a été bloqué, jour par jour")) {
            BlockStats.init(this)
            BlockStats.save()
            AlertDialog.Builder(this).setTitle(T("Statistiques du bloqueur")).setMessage(BlockStats.summary())
                .setPositiveButton("OK", null)
                .setNeutralButton(T("Remettre à zéro")) { _, _ ->
                    AlertDialog.Builder(this).setTitle(T("Remettre les statistiques à zéro ?"))
                        .setPositiveButton(T("Remettre à zéro")) { _, _ -> BlockStats.reset(); toast(T("Statistiques remises à zéro")) }
                        .setNegativeButton(T("Annuler"), null).show()
                }.show()
        }
        action(T("Mettre à jour les listes de filtres"), T(settings.listsStatus.ifBlank { "Mise à jour automatique tous les 4 jours" })) {
            toast(T("Mise à jour des listes…"))
            Filters.updateAsync(settings) { toast(T("Listes à jour")); build() }
        }

        section(T("Navigation"))
        val engines = listOf("google" to "Google", "duckduckgo" to "DuckDuckGo", "qwant" to "Qwant", "bing" to "Bing", "ecosia" to "Ecosia", "brave" to "Brave Search")
        action(T("Moteur de recherche"), engines.firstOrNull { it.first == settings.searchEngine }?.second ?: "Google") {
            AlertDialog.Builder(this).setTitle(T("Moteur de recherche"))
                .setSingleChoiceItems(engines.map { it.second }.toTypedArray(), engines.indexOfFirst { it.first == settings.searchEngine }) { d, i ->
                    settings.searchEngine = engines[i].first
                    d.dismiss()
                    build()
                }.show()
        }
        val darks = listOf("off" to T("Non"), "auto" to T("Comme le téléphone"), "on" to T("Toujours"))
        action(T("Mode sombre des sites"), (darks.firstOrNull { it.first == settings.darkMode }?.second ?: T("Non")) + T(" — pour les sites qui n'ont pas de thème sombre")) {
            AlertDialog.Builder(this).setTitle(T("Mode sombre des sites"))
                .setSingleChoiceItems(darks.map { it.second }.toTypedArray(), darks.indexOfFirst { it.first == settings.darkMode }) { d, i ->
                    settings.darkMode = darks[i].first
                    d.dismiss()
                    build()
                }.show()
        }
        toggle(T("Sous-titres des vidéos en français"), T("Les sous-titres sont traduits par Google (pour les onglets ouverts ensuite)."), settings.subsFr) { settings.subsFr = it }
        toggle(T("Rouvrir les onglets au démarrage"), T("Les onglets privés ne sont jamais gardés."), settings.restoreTabs) { settings.restoreTabs = it }
        val keep = listOf(30 to T("30 jours"), 7 to T("7 jours"), -1 to T("Toujours"), 0 to T("Ne pas garder d'historique"))
        action(T("Historique"), keep.firstOrNull { it.first == settings.historyDays }?.second ?: T("30 jours")) {
            AlertDialog.Builder(this).setTitle(T("Garder l'historique"))
                .setSingleChoiceItems(keep.map { it.second }.toTypedArray(), keep.indexOfFirst { it.first == settings.historyDays }) { d, i ->
                    settings.historyDays = keep[i].first
                    d.dismiss()
                    build()
                }.show()
        }
        action(T("Effacer les données de navigation"), T("Cookies, cache, données des sites et historique")) {
            AlertDialog.Builder(this).setMessage(T("Tu seras déconnecté des sites. Effacer cookies, cache, données des sites et historique ?"))
                .setPositiveButton(T("Effacer")) { _, _ ->
                    CookieManager.getInstance().removeAllCookies(null)
                    WebStorage.getInstance().deleteAllData()
                    WebView(this).apply { clearCache(true); destroy() }
                    Store(this).clearHistory()
                    toast(T("Données effacées"))
                }.setNegativeButton(T("Annuler"), null).show()
        }

        section(T("Mises à jour de RustNgo"))
        toggle(T("Chercher les nouvelles versions chaque jour"), T("Depuis la page des versions sur GitHub. Rien n'est installé sans ton accord."), settings.autoUpdate) { settings.autoUpdate = it }
        action(T("Rechercher une mise à jour"), T("Version installée : ${Updater.currentVersion(this)}")) {
            toast("Recherche…")
            Updater.check(this) { info, err ->
                when {
                    err != null -> toast(T("Impossible de vérifier : $err"))
                    info == null -> toast(T("RustNgo est à jour"))
                    else -> Updater.offer(this, info, settings)
                }
            }
        }

        section(T("À propos"))
        val version = try {
            packageManager.getPackageInfo(packageName, 0).versionName
        } catch (_: Exception) {
            ""
        }
        action(T("RustNgo pour Android $version"), T("Code source (licence MIT) : github.com/Ardiiigamer/RustNgo")) {
            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://github.com/Ardiiigamer/RustNgo")).setClass(this, BrowserActivity::class.java))
        }
    }

    private fun title(s: String, size: Float) {
        box.addView(TextView(this).apply {
            text = s
            textSize = size
            setTextColor(getColor(R.color.text))
            setTypeface(typeface, Typeface.BOLD)
            setPadding(0, dp(8), 0, dp(4))
        })
    }

    private fun section(s: String) {
        box.addView(TextView(this).apply {
            text = s
            textSize = 13f
            setTextColor(getColor(R.color.brand))
            setTypeface(typeface, Typeface.BOLD)
            setPadding(0, dp(22), 0, dp(6))
        })
    }

    private fun toggle(label: String, hint: String, value: Boolean, change: (Boolean) -> Unit) {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, dp(10), 0, dp(10))
        }
        val sw = Switch(this).apply {
            text = label
            textSize = 16f
            setTextColor(getColor(R.color.text))
            isChecked = value
            setOnCheckedChangeListener { _, on -> change(on) }
        }
        row.addView(sw)
        if (hint.isNotEmpty()) row.addView(hintView(hint))
        box.addView(row, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }

    private fun action(label: String, hint: String, onClick: () -> Unit) {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, dp(12), 0, dp(12))
            isClickable = true
            isFocusable = true
            setOnClickListener { onClick() }
            val attrs = obtainStyledAttributes(intArrayOf(android.R.attr.selectableItemBackground))
            background = attrs.getDrawable(0)
            attrs.recycle()
        }
        row.addView(TextView(this).apply {
            text = label
            textSize = 16f
            setTextColor(getColor(R.color.text))
        })
        if (hint.isNotEmpty()) row.addView(hintView(hint))
        box.addView(row, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }

    private fun hintView(s: String) = TextView(this).apply {
        text = s
        textSize = 13f
        setTextColor(getColor(R.color.muted))
        setPadding(0, dp(2), 0, 0)
        textAlignment = View.TEXT_ALIGNMENT_VIEW_START
    }

    private fun dp(v: Int) = (v * resources.displayMetrics.density).toInt()

    private fun toast(s: String) = Toast.makeText(this, s, Toast.LENGTH_SHORT).show()
}
