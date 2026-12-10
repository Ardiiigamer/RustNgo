package com.ardiiigamer.rustngo

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.Calendar
import java.util.Locale

/**
 * Statistiques du bloqueur, gardées sur le téléphone : éléments bloqués jour par jour (90 jours),
 * domaines les plus bloqués (jamais ceux des onglets privés). Une seule instance pour toute l'appli.
 */
object BlockStats {
    /** taille moyenne retenue pour estimer les données évitées */
    const val AVG_BYTES = 30L * 1024

    private var file: File? = null
    private val days = LinkedHashMap<String, Long>()
    private val domains = HashMap<String, Long>()
    private var total = 0L
    private var popups = 0L
    private var since = ""
    private var dirty = false

    @Synchronized
    fun init(ctx: Context) {
        if (file != null) return
        val f = File(ctx.filesDir, "stats-bloqueur.json")
        file = f
        try {
            val o = JSONObject(f.readText())
            total = o.optLong("total")
            popups = o.optLong("popups")
            since = o.optString("since")
            o.optJSONObject("days")?.let { d -> for (k in d.keys()) days[k] = d.optLong(k) }
            o.optJSONObject("domains")?.let { d -> for (k in d.keys()) domains[k] = d.optLong(k) }
        } catch (_: Exception) {
        }
    }

    fun today(c: Calendar = Calendar.getInstance()): String =
        String.format(Locale.US, "%04d-%02d-%02d", c.get(Calendar.YEAR), c.get(Calendar.MONTH) + 1, c.get(Calendar.DAY_OF_MONTH))

    /** Domaine principal (« pubs.exemple.co.uk » → « exemple.co.uk »), comme sur le PC. */
    fun site(host: String): String {
        val h = host.trimEnd('.').lowercase()
        if (h.contains(':') || h.all { it.isDigit() || it == '.' }) return h
        val l = h.split('.')
        if (l.size <= 2) return l.joinToString(".")
        val n = l.size
        val take = if (l[n - 1].length == 2 && l[n - 2] in setOf("co", "com", "net", "org", "gouv", "gov", "ac", "edu", "ne", "or", "asso")) 3 else 2
        return l.subList(n - take, n).joinToString(".")
    }

    /** Un élément bloqué. `host` vide en navigation privée (le domaine n'est pas noté). */
    @Synchronized
    fun add(popup: Boolean, host: String) {
        val d = today()
        if (since.isEmpty()) since = d
        days[d] = (days[d] ?: 0) + 1
        total++
        if (popup) popups++
        if (host.isNotEmpty() && host.length <= 100) {
            val s = site(host)
            domains[s] = (domains[s] ?: 0) + 1
            if (domains.size > 600) {
                val keep = domains.entries.sortedByDescending { it.value }.take(400).associate { it.key to it.value }
                domains.clear()
                domains.putAll(keep)
            }
        }
        while (days.size > 90) days.remove(days.keys.first())
        dirty = true
    }

    @Synchronized
    fun save() {
        val f = file ?: return
        if (!dirty) return
        dirty = false
        try {
            val o = JSONObject().put("total", total).put("popups", popups).put("since", since)
                .put("days", JSONObject(days as Map<*, *>)).put("domains", JSONObject(domains as Map<*, *>))
            val tmp = File(f.path + ".tmp")
            tmp.writeText(o.toString())
            tmp.renameTo(f)
        } catch (_: Exception) {
        }
    }

    @Synchronized
    fun reset() {
        days.clear()
        domains.clear()
        total = 0
        popups = 0
        since = ""
        dirty = true
        save()
    }

    private fun lastDays(n: Int): Long {
        val c = Calendar.getInstance()
        var sum = 0L
        repeat(n) {
            sum += days[today(c)] ?: 0
            c.add(Calendar.DAY_OF_MONTH, -1)
        }
        return sum
    }

    /** Résumé lisible pour la fenêtre des statistiques. */
    @Synchronized
    fun summary(): String {
        if (total == 0L) return T("Rien de bloqué pour le moment.")
        fun n(x: Long) = String.format(I18n.locale(), "%,d", x)
        val mb = total * AVG_BYTES / (1024.0 * 1024.0)
        val data = if (mb >= 1024) String.format(I18n.locale(), "%.1f " + T("Go"), mb / 1024) else String.format(I18n.locale(), "%.0f " + T("Mo"), mb)
        val sb = StringBuilder()
        sb.append(T("Aujourd'hui : ${n(lastDays(1))}\n7 derniers jours : ${n(lastDays(7))}\n30 derniers jours : ${n(lastDays(30))}\n\n"))
        val from = if (since.length == 10) since.substring(8) + "/" + since.substring(5, 7) + "/" + since.substring(0, 4) else since
        val s = if (total > 1) "s" else ""
        sb.append(T("${n(total)} élément$s bloqué$s depuis le $from, dont ${n(popups)} fenêtre${if (popups > 1) "s" else ""} surgissante${if (popups > 1) "s" else ""}. Environ $data de téléchargements évités (estimation : 30 Ko par élément)."))
        val top = domains.entries.sortedByDescending { it.value }.take(10)
        if (top.isNotEmpty()) sb.append(T("\n\nLes plus bloqués :\n")).append(top.joinToString("\n") { "• ${it.key} (${n(it.value)})" })
        sb.append(T("\n\nCompté sur ce téléphone seulement. En navigation privée, les domaines ne sont pas notés."))
        return sb.toString()
    }
}
