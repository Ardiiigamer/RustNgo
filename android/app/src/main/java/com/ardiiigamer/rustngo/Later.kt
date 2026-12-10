package com.ardiiigamer.rustngo

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.Calendar
import java.util.Locale

/** « Lire plus tard » : le texte des articles gardés sur le téléphone, lisible sans connexion. */
class LaterStore(ctx: Context) {
    class Item(val id: String, val url: String, val title: String, val site: String, val ts: Long, val words: Int, var read: Boolean)

    private val dir = File(ctx.filesDir, "plus-tard")
    private val index = File(dir, "liste.json")
    val items = mutableListOf<Item>()

    init {
        try {
            val a = JSONArray(index.readText())
            for (i in 0 until a.length()) {
                val o = a.getJSONObject(i)
                items.add(Item(o.optString("id"), o.optString("url"), o.optString("title"), o.optString("site"), o.optLong("ts"), o.optInt("words"), o.optBoolean("read")))
            }
        } catch (_: Exception) {
        }
    }

    private fun valid(id: String) = id.length == 16 && id.all { it in '0'..'9' || it in 'a'..'f' }

    private fun save() {
        try {
            dir.mkdirs()
            val a = JSONArray()
            for (x in items) a.put(JSONObject().put("id", x.id).put("url", x.url).put("title", x.title).put("site", x.site).put("ts", x.ts).put("words", x.words).put("read", x.read))
            val tmp = File(index.path + ".tmp")
            tmp.writeText(a.toString())
            tmp.renameTo(index)
        } catch (_: Exception) {
        }
    }

    /** Article envoyé par le mode lecture : vérifié par le cœur Rust, puis gardé. Faux s'il est refusé. */
    fun add(raw: String): Boolean {
        val clean = Core.nLaterClean(raw, System.currentTimeMillis())
        if (clean.isEmpty()) return false
        val o = try { JSONObject(clean) } catch (_: Exception) { return false }
        val id = o.optString("id")
        if (!valid(id)) return false
        try {
            dir.mkdirs()
            File(dir, "$id.json").writeText(clean)
        } catch (_: Exception) {
            return false
        }
        items.removeAll { it.id == id }
        items.add(0, Item(id, o.optString("url"), o.optString("title"), o.optString("site"), o.optLong("ts"), o.optInt("words"), false))
        while (items.size > 300) File(dir, items.removeAt(items.size - 1).id + ".json").delete()
        save()
        return true
    }

    /** Page de lecture (sans script) d'un article gardé. */
    fun html(id: String): String? {
        if (!valid(id)) return null
        val text = try { File(dir, "$id.json").readText() } catch (_: Exception) { return null }
        val ts = items.firstOrNull { it.id == id }?.ts ?: System.currentTimeMillis()
        val c = Calendar.getInstance().apply { timeInMillis = ts }
        val on = String.format(Locale.FRANCE, "%02d/%02d/%04d", c.get(Calendar.DAY_OF_MONTH), c.get(Calendar.MONTH) + 1, c.get(Calendar.YEAR))
        return Core.nLaterHtml(text, on).ifEmpty { null }
    }

    fun markRead(id: String) {
        val x = items.firstOrNull { it.id == id } ?: return
        if (!x.read) {
            x.read = true
            save()
        }
    }

    fun remove(id: String) {
        if (valid(id)) File(dir, "$id.json").delete()
        items.removeAll { it.id == id }
        save()
    }
}
