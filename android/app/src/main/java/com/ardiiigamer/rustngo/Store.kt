package com.ardiiigamer.rustngo

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/** Réglages (identiques dans l'esprit à la version Windows). */
class Settings(ctx: Context) {
    private val p = ctx.getSharedPreferences("reglages", Context.MODE_PRIVATE)

    var searchEngine: String
        get() = p.getString("search_engine", "google") ?: "google"
        set(v) = p.edit().putString("search_engine", v).apply()
    var adblock: Boolean
        get() = p.getBoolean("adblock", true)
        set(v) = p.edit().putBoolean("adblock", v).apply()
    var cookieBanners: Boolean
        get() = p.getBoolean("cookie_banners", true)
        set(v) = p.edit().putBoolean("cookie_banners", v).apply()
    var securityChecks: Boolean
        get() = p.getBoolean("security_checks", true)
        set(v) = p.edit().putBoolean("security_checks", v).apply()
    var restoreTabs: Boolean
        get() = p.getBoolean("restore_tabs", true)
        set(v) = p.edit().putBoolean("restore_tabs", v).apply()
    var blockThirdPartyCookies: Boolean
        get() = p.getBoolean("third_party_cookies_blocked", true)
        set(v) = p.edit().putBoolean("third_party_cookies_blocked", v).apply()
    var historyDays: Int
        get() = p.getInt("history_days", 30)
        set(v) = p.edit().putInt("history_days", v).apply()
    var allowlist: Set<String>
        get() = p.getStringSet("allowlist", emptySet())?.toSet() ?: emptySet()
        set(v) = p.edit().putStringSet("allowlist", v).apply()
    var securityIgnored: Set<String>
        get() = p.getStringSet("security_ignored", emptySet())?.toSet() ?: emptySet()
        set(v) = p.edit().putStringSet("security_ignored", v).apply()
    var listsStatus: String
        get() = p.getString("lists_status", "") ?: ""
        set(v) = p.edit().putString("lists_status", v).apply()
    var autoUpdate: Boolean
        get() = p.getBoolean("auto_update", true)
        set(v) = p.edit().putBoolean("auto_update", v).apply()
    var lastUpdateCheck: Long
        get() = p.getLong("last_update_check", 0)
        set(v) = p.edit().putLong("last_update_check", v).apply()
    /** Mode sombre des sites : "off", "auto" (comme le téléphone) ou "on" */
    var darkMode: String
        get() = p.getString("dark_mode", "off") ?: "off"
        set(v) = p.edit().putString("dark_mode", v).apply()
    var subsFr: Boolean
        get() = p.getBoolean("subs_fr", false)
        set(v) = p.edit().putBoolean("subs_fr", v).apply()
    /** Réglages du mode lecture (taille, police, thème, vitesse de la voix), en JSON */
    var readerPrefs: String
        get() = p.getString("reader_prefs", "{}") ?: "{}"
        set(v) = p.edit().putString("reader_prefs", v).apply()
    /** Langue de l'interface : "auto" (comme le téléphone), "fr", "en" ou "zh" */
    var language: String
        get() = p.getString("language", "auto") ?: "auto"
        set(v) = p.edit().putString("language", v).apply()
    var skippedVersion: String
        get() = p.getString("skipped_version", "") ?: ""
        set(v) = p.edit().putString("skipped_version", v).apply()

    fun siteAllowed(host: String): Boolean = allowlist.any { host == it || host.endsWith(".$it") }

    fun allowJson(): String = JSONArray(allowlist.toList()).toString()
}

data class Entry(val url: String, var title: String, val ts: Long)

/** Historique et favoris, enregistrés dans des fichiers JSON privés à l'appli. */
class Store(ctx: Context) {
    private val histFile = File(ctx.filesDir, "historique.json")
    private val favFile = File(ctx.filesDir, "favoris.json")
    private val sessionFile = File(ctx.filesDir, "session.json")
    val history = mutableListOf<Entry>()
    val bookmarks = mutableListOf<Entry>()

    init {
        load(histFile, history)
        load(favFile, bookmarks)
    }

    private fun load(f: File, into: MutableList<Entry>) {
        try {
            if (!f.exists()) return
            val a = JSONArray(f.readText())
            for (i in 0 until a.length()) {
                val o = a.getJSONObject(i)
                into.add(Entry(o.getString("u"), o.optString("t"), o.optLong("ts")))
            }
        } catch (_: Exception) {
        }
    }

    private fun save(f: File, list: List<Entry>) {
        try {
            val a = JSONArray()
            for (e in list) a.put(JSONObject().put("u", e.url).put("t", e.title).put("ts", e.ts))
            val tmp = File(f.path + ".tmp")
            tmp.writeText(a.toString())
            tmp.renameTo(f)
        } catch (_: Exception) {
        }
    }

    fun addHistory(url: String, title: String, days: Int) {
        if (days == 0 || !url.startsWith("http")) return
        val last = history.lastOrNull()
        if (last != null && last.url == url) {
            if (title.isNotBlank()) last.title = title
        } else {
            history.add(Entry(url, title, System.currentTimeMillis()))
        }
        if (days > 0) {
            val limit = System.currentTimeMillis() - days * 86_400_000L
            history.removeAll { it.ts < limit }
        }
        while (history.size > 3000) history.removeAt(0)
        save(histFile, history)
    }

    fun setTitle(url: String, title: String) {
        val e = history.lastOrNull { it.url == url } ?: return
        if (title.isNotBlank() && e.title != title) {
            e.title = title
            save(histFile, history)
        }
    }

    fun clearHistory() {
        history.clear()
        save(histFile, history)
    }

    fun removeHistory(e: Entry) {
        history.remove(e)
        save(histFile, history)
    }

    /** Propositions pour la barre d'adresse : favoris d'abord, puis historique récent (sans doublon). */
    fun suggest(text: String, n: Int): List<Entry> {
        val q = text.trim().lowercase()
        if (q.isEmpty()) return emptyList()
        val seen = HashSet<String>()
        val out = ArrayList<Entry>()
        fun take(list: List<Entry>) {
            for (e in list) {
                if (out.size >= n) return
                val bare = e.url.removePrefix("https://").removePrefix("http://").removePrefix("www.")
                if ((bare.lowercase().startsWith(q) || e.url.lowercase().contains(q) || e.title.lowercase().contains(q)) && seen.add(e.url)) out.add(e)
            }
        }
        take(bookmarks)
        take(history.asReversed())
        return out
    }

    fun isBookmarked(url: String) = bookmarks.any { it.url == url }

    fun toggleBookmark(url: String, title: String): Boolean {
        val existing = bookmarks.firstOrNull { it.url == url }
        if (existing != null) bookmarks.remove(existing) else bookmarks.add(0, Entry(url, title, System.currentTimeMillis()))
        save(favFile, bookmarks)
        return existing == null
    }

    /** Favoris après synchronisation avec le PC (liste commune aux deux). */
    fun setBookmarks(list: List<Entry>) {
        bookmarks.clear()
        bookmarks.addAll(list)
        save(favFile, bookmarks)
    }

    /** Historique reçu du PC : ajouté sans doublon, dans l'ordre chronologique. Nombre de pages ajoutées. */
    fun mergeHistory(list: List<Entry>, days: Int): Int {
        if (days == 0 || list.isEmpty()) return 0
        val seen = history.mapTo(HashSet()) { it.url + "\u0000" + it.ts }
        var n = 0
        for (e in list) {
            if (e.url.startsWith("http") && e.ts > 0 && seen.add(e.url + "\u0000" + e.ts)) {
                history.add(Entry(e.url.take(4000), e.title.take(300), e.ts))
                n++
            }
        }
        if (n == 0) return 0
        history.sortBy { it.ts }
        if (days > 0) {
            val limit = System.currentTimeMillis() - days * 86_400_000L
            history.removeAll { it.ts < limit }
        }
        while (history.size > 3000) history.removeAt(0)
        save(histFile, history)
        return n
    }

    fun removeBookmark(e: Entry) {
        bookmarks.remove(e)
        save(favFile, bookmarks)
    }

    /** Sites les plus visités (pour la page Nouvel onglet). */
    fun topSites(n: Int): List<Pair<String, String>> {
        val counts = HashMap<String, Pair<Int, String>>()
        for (e in history.asReversed().take(5000)) {
            val host = Core.nHost(e.url)
            if (host.isEmpty()) continue
            val origin = e.url.split('/').take(3).joinToString("/")
            val c = counts[host]
            counts[host] = if (c == null) Pair(1, origin) else Pair(c.first + 1, c.second)
        }
        return counts.entries.sortedByDescending { it.value.first }.take(n).map { Pair(it.value.second, it.key) }
    }

    fun saveSession(urls: List<String>, active: Int) {
        try {
            sessionFile.writeText(JSONObject().put("tabs", JSONArray(urls)).put("active", active).toString())
        } catch (_: Exception) {
        }
    }

    fun loadSession(): Pair<List<String>, Int> {
        return try {
            val o = JSONObject(sessionFile.readText())
            val a = o.getJSONArray("tabs")
            Pair((0 until a.length()).map { a.getString(it) }, o.optInt("active"))
        } catch (_: Exception) {
            Pair(emptyList(), 0)
        }
    }
}

/** Où tu en es dans chaque série de scans (le dernier chapitre lu et la position dans la page). */
class Reading(ctx: Context) {
    class Pos(val series: String, var name: String, var num: Double, var url: String, var title: String, var frac: Double, var ts: Long)

    private val file = File(ctx.filesDir, "lectures.json")
    val items = mutableListOf<Pos>()

    init {
        try {
            val a = JSONArray(file.readText())
            for (i in 0 until a.length()) {
                val o = a.getJSONObject(i)
                items.add(Pos(o.optString("series"), o.optString("name"), o.optDouble("num", 0.0), o.optString("url"), o.optString("title"), o.optDouble("frac", 0.0), o.optLong("ts")))
            }
        } catch (_: Exception) {
        }
    }

    private fun save() {
        try {
            val a = JSONArray()
            for (r in items) a.put(JSONObject().put("series", r.series).put("name", r.name).put("num", r.num).put("url", r.url).put("title", r.title).put("frac", r.frac).put("ts", r.ts))
            val tmp = File(file.path + ".tmp")
            tmp.writeText(a.toString())
            tmp.renameTo(file)
        } catch (_: Exception) {
        }
    }

    /** Nouveau chapitre ouvert : la série remonte en tête (150 séries au plus). */
    fun chapter(series: String, name: String, num: Double, url: String, title: String) {
        if (series.isBlank() || !url.startsWith("http")) return
        val old = items.firstOrNull { it.series == series }
        items.removeAll { it.series == series }
        val same = old != null && old.url == url
        items.add(0, Pos(series.take(200), name.take(120).ifBlank { old?.name ?: title.take(120) }, num, url.take(2000), title.take(160), if (same) old!!.frac else 0.0, System.currentTimeMillis()))
        while (items.size > 150) items.removeAt(items.size - 1)
        save()
    }

    fun progress(series: String, url: String, frac: Double) {
        val r = items.firstOrNull { it.series == series && it.url == url } ?: return
        r.frac = frac.coerceIn(0.0, 1.0)
        r.ts = System.currentTimeMillis()
        save()
    }

    fun remove(series: String) {
        items.removeAll { it.series == series }
        save()
    }

    /** Positions reçues du PC : pour chaque série, la plus récente gagne. */
    fun merge(list: List<Pos>): Boolean {
        var changed = false
        for (x in list) {
            if (x.series.isBlank() || !x.url.startsWith("http")) continue
            val old = items.firstOrNull { it.series == x.series }
            if (old != null && old.ts >= x.ts) continue
            if (old != null) items.remove(old)
            val name = x.name.ifBlank { old?.name ?: "" }
            items.add(Pos(x.series.take(200), name.take(120), if (x.num > 0) x.num else 0.0, x.url.take(2000), x.title.take(160), x.frac.coerceIn(0.0, 1.0), x.ts))
            changed = true
        }
        if (changed) {
            items.sortByDescending { it.ts }
            while (items.size > 150) items.removeAt(items.size - 1)
            save()
        }
        return changed
    }
}

