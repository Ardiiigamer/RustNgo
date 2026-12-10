package com.ardiiigamer.rustngo

import android.content.Context
import org.json.JSONObject
import java.util.Locale

/**
 * Langue de l'interface : le texte est écrit en français dans le code et traduit au moment de
 * l'afficher, avec les mêmes dictionnaires que la version PC (i18n/en.json, i18n/zh.json).
 * Une clé qui contient « {} » est un modèle : « {} élément(s) bloqué(s) » traduit aussi
 * « 12 élément(s) bloqué(s) », et les parties variables sont traduites à leur tour.
 */
object I18n {
    @Volatile var lang = "fr"
        private set
    @Volatile private var dict: Map<String, String> = emptyMap()
    @Volatile private var patterns: List<Pair<Regex, String>> = emptyList()
    private val cache = java.util.concurrent.ConcurrentHashMap<String, String>()

    /** Réglage enregistré : "auto" (comme le téléphone), "fr", "en" ou "zh". */
    fun setting(ctx: Context): String =
        ctx.getSharedPreferences("reglages", Context.MODE_PRIVATE).getString("language", "auto") ?: "auto"

    fun init(ctx: Context) {
        val sys = Locale.getDefault().toLanguageTag()
        val code = try { Core.nSetLang(setting(ctx), sys) } catch (_: Throwable) { "fr" }
        if (code == lang && (code == "fr" || dict.isNotEmpty())) return
        val d = HashMap<String, String>()
        val p = ArrayList<Pair<Regex, String>>()
        if (code != "fr") {
            val o = try { JSONObject(Core.nI18nDict()) } catch (_: Exception) { JSONObject() }
            for (k in o.keys()) {
                val v = o.optString(k)
                if (v.isEmpty()) continue
                d[k] = v
                if (k.contains("{}")) {
                    val re = k.split("{}").joinToString("([\\s\\S]*?)", "^", "$") { Regex.escape(it) }
                    p.add(Regex(re) to v)
                }
            }
            // les modèles les plus précis d'abord (le plus de texte fixe)
            p.sortByDescending { it.first.pattern.length }
        }
        cache.clear()
        dict = d
        patterns = p
        lang = code
    }

    private val words = Regex("(^|[\\s'’])(le|la|les|des|du|de|dans|cet|cette|ce|pour|avec|sur|une|un|et|est|pas|ne|tu|ton|ta|tes|qui|que|au|aux|en|à)(?=[\\s'’]|$)", RegexOption.IGNORE_CASE)
    private fun sentence(g: String) = words.findAll(g).count() >= 2

    private fun norm(s: String) = s.trim().replace(Regex("\\s+"), " ")

    private fun fill(t: String, a: List<String>): String {
        var i = 0
        return Regex("\\{(\\d*)\\}").replace(t) { m ->
            val n = m.groupValues[1]
            val k = if (n.isEmpty()) i++ else n.toInt()
            a.getOrNull(k) ?: ""
        }
    }

    /** Traduction d'un texte entier, ou null s'il n'est pas dans le dictionnaire. */
    private fun lookup(s: String, depth: Int): String? {
        val k = norm(s)
        if (k.isEmpty()) return null
        dict[k]?.let { return it }
        if (depth > 6 || k.length > 3000) return null
        for ((re, v) in patterns) {
            val m = re.matchEntire(k) ?: continue
            // une partie variable qui est elle-même une phrase française non traduite : modèle suivant
            var ok = true
            val parts = m.groupValues.drop(1).map { g ->
                val t = lookup(g, depth + 1)
                if (t == null && sentence(g)) ok = false
                t ?: g
            }
            if (ok) return fill(v, parts)
        }
        return null
    }

    /** Le texte est-il déjà dans la langue de l'interface ? (`detected` : langue trouvée par Google) */
    fun isTarget(detected: String): Boolean {
        val l = detected.lowercase()
        return if (lang == "zh") l == "zh-cn" || l == "zh" else l.startsWith(lang)
    }

    /** Texte traduit dans la langue choisie (le texte tel quel en français ou s'il est inconnu). */
    fun tr(s: String): String {
        if (lang == "fr" || s.isBlank()) return s
        cache[s]?.let { return it }
        val lead = s.takeWhile { it.isWhitespace() }
        val tail = s.takeLastWhile { it.isWhitespace() }
        val t = lookup(s, 0)?.let { lead + it + tail } ?: s
        if (cache.size < 2000) cache[s] = t
        return t
    }

    /** Modèle avec des « {} » remplis par les valeurs données, dans l'ordre. */
    fun trf(s: String, vararg a: Any?): String {
        val parts = a.map { it?.toString() ?: "" }
        if (lang == "fr") return fill(s, parts)
        val t = dict[norm(s)] ?: return fill(s, parts)
        return fill(t, parts)
    }
}

/** Locale des nombres et des dates. */
fun I18n.locale(): Locale = when (lang) { "en" -> Locale.UK; "zh" -> Locale.SIMPLIFIED_CHINESE; else -> Locale.FRANCE }

/** Textes d'une mise en page XML (libellés, indications, descriptions pour l'accessibilité). */
private val viewTexts = java.util.WeakHashMap<android.view.View, Array<String?>>()

fun I18n.translateViews(v: android.view.View) {
    // [description, indication, texte d'origine, dernier texte posé]
    val o = viewTexts.getOrPut(v) {
        arrayOf(v.contentDescription?.toString(), (v as? android.widget.TextView)?.hint?.toString(),
            (v as? android.widget.TextView)?.takeIf { it !is android.widget.EditText }?.text?.toString(), null)
    }
    o[0]?.let { v.contentDescription = tr(it) }
    if (v is android.widget.TextView) {
        o[1]?.let { v.hint = tr(it) }
        val orig = o[2]
        // texte changé depuis par l'appli (compteur…) : on n'y touche plus
        if (v !is android.widget.EditText && !orig.isNullOrEmpty() && (o[3] == null || v.text.toString() == o[3])) {
            val t = tr(orig)
            v.text = t
            o[3] = t
        }
    }
    if (v is android.view.ViewGroup) for (i in 0 until v.childCount) translateViews(v.getChildAt(i))
}

/** Raccourci : texte de l'interface dans la langue choisie. */
fun T(s: String): String = I18n.tr(s)

/** Raccourci : modèle « … {} … » rempli puis traduit. */
fun T(s: String, vararg a: Any?): String = I18n.trf(s, *a)
