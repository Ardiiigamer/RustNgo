package com.ardiiigamer.rustngo

import android.os.Handler
import android.os.Looper
import org.json.JSONArray
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import kotlin.concurrent.thread

/** Listes de filtres : chargement du moteur au démarrage, mise à jour tous les 4 jours. */
object Filters {
    @Volatile var ready = false
    @Volatile var busy = false
    @Volatile var youtube: String = ""
    @Volatile var security: String = ""
    private lateinit var dir: File
    private val main = Handler(Looper.getMainLooper())

    fun start(files: File, settings: Settings, onReady: () -> Unit) {
        dir = File(files, "filtres").apply { mkdirs() }
        thread(name = "filtres") {
            val status = Core.nInit(dir.path, settings.cookieBanners, "")
            youtube = Core.nYoutubeScript()
            security = Core.nSecurityScript()
            ready = true
            if (settings.listsStatus.isEmpty()) settings.listsStatus = status
            main.post(onReady)
            update(settings, false, onReady)
        }
    }

    /** Télécharge les listes si besoin (ou si `force`), puis reconstruit le moteur. */
    fun update(settings: Settings, force: Boolean, done: () -> Unit) {
        if (busy || !::dir.isInitialized) return
        busy = true
        try {
            val lists = JSONArray(Core.nListsToFetch(dir.path, settings.cookieBanners, force))
            if (lists.length() == 0) return
            for (i in 0 until lists.length()) {
                val item = lists.getJSONArray(i)
                download(item.getString(1), File(dir, item.getString(0) + ".part"))
            }
            settings.listsStatus = Core.nRebuild(dir.path, settings.cookieBanners, "")
            main.post(done)
        } catch (_: Exception) {
        } finally {
            busy = false
        }
    }

    fun updateAsync(settings: Settings, done: () -> Unit) {
        thread(name = "listes") { update(settings, true, done) }
    }

    private fun download(url: String, to: File) {
        var c: HttpURLConnection? = null
        try {
            c = URL(url).openConnection() as HttpURLConnection
            c.connectTimeout = 20_000
            c.readTimeout = 60_000
            c.instanceFollowRedirects = true
            c.setRequestProperty("User-Agent", "RustNgo-Android")
            if (c.responseCode != 200) return
            c.inputStream.use { input -> to.outputStream().use { input.copyTo(it) } }
        } catch (_: Exception) {
            to.delete()
        } finally {
            c?.disconnect()
        }
    }
}
