package com.ardiiigamer.rustngo

import org.json.JSONArray
import org.json.JSONObject

/**
 * Traduction dans la langue de l'interface avec le même cœur que la version Windows (android/rust) : RustNgo
 * prépare les demandes à Google et met en forme les réponses ; l'appli fait seulement l'envoi.
 * Appels bloquants : toujours depuis un fil de travail.
 */
object Translator {
    private const val UA = "Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36"
    private val cache = object : LinkedHashMap<String, String>(512, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, String>?) = size > 4000
    }
    @Volatile private var pauseUntil = 0L

    /** Textes traduits (null : garder l'original) et langue principale. */
    fun translate(texts: List<String>, spoken: Boolean): Pair<List<String?>, String> {
        val out = arrayOfNulls<String>(texts.size)
        val todo = ArrayList<Int>()
        val key = { t: String -> I18n.lang + (if (spoken) "s\u0001" else "p\u0001") + t.trim() }
        synchronized(cache) {
            for (i in texts.indices) {
                val c = cache[key(texts[i])]
                if (c != null) out[i] = c else todo.add(i)
            }
        }
        var lang = ""
        if (todo.isNotEmpty() && System.currentTimeMillis() >= pauseUntil) {
            val sub = JSONArray(todo.map { texts[it] }).toString()
            val urls = try { JSONArray(Core.nTrPrepare(sub)) } catch (_: Exception) { JSONArray() }
            val bodies = JSONArray()
            for (u in 0 until urls.length()) {
                val r = Net.get(urls.optString(u), mapOf("User-Agent" to UA))
                if (r.status == 200) {
                    bodies.put(r.body)
                } else {
                    bodies.put(JSONObject.NULL)
                    // Google refuse pour l'instant : on le laisse tranquille une minute
                    if (r.status == 429 || r.status == 403 || r.status >= 500) pauseUntil = System.currentTimeMillis() + 60_000
                }
            }
            val res = try { JSONObject(Core.nTrFinish(sub, bodies.toString(), spoken)) } catch (_: Exception) { JSONObject() }
            val o = res.optJSONArray("out")
            lang = res.optString("lang")
            synchronized(cache) {
                for ((k, i) in todo.withIndex()) {
                    if (o == null || o.isNull(k)) continue
                    val v = o.optString(k)
                    if (v.isNotEmpty()) {
                        out[i] = v
                        cache[key(texts[i])] = v
                    }
                }
            }
        }
        return out.toList() to lang
    }

    /** Fichier de sous-titres (WebVTT, SRT, ASS) entièrement traduit, ou null. */
    fun translateFile(text: String): String? {
        val list = Core.nSubTexts(text)
        if (list.isEmpty()) return null
        val arr = JSONArray(list)
        val texts = (0 until arr.length()).map { arr.optString(it) }
        val (out, lang) = translate(texts, true)
        if (I18n.isTarget(lang) || out.none { it != null }) return null
        return Core.nSubRebuild(text, JSONArray(out.map { it ?: JSONObject.NULL }).toString()).ifEmpty { null }
    }
}
