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
