package com.ardiiigamer.rustngo

import java.io.ByteArrayOutputStream
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest

/** Requêtes HTTPS faites par RustNgo lui-même (API Travelpayouts, versions GitHub). Jamais sur le fil de l'interface. */
object Net {
    class Res(val status: Int, val body: String, val error: String?)

    private fun open(url: String, headers: Map<String, String>): HttpURLConnection {
        val c = URL(url).openConnection() as HttpURLConnection
        c.connectTimeout = 20_000
        c.readTimeout = 30_000
        c.useCaches = false
        c.instanceFollowRedirects = true
        c.setRequestProperty("User-Agent", "RustNgo-Android")
        if (headers.keys.none { it.equals("accept", true) }) c.setRequestProperty("Accept", "application/json")
        for ((k, v) in headers) if (!v.contains('\n') && !v.contains('\r')) c.setRequestProperty(k, v)
        return c
    }

    /** GET d'un texte (au plus 8 Mo). Code 0 si le serveur est injoignable. */
    fun get(url: String, headers: Map<String, String> = emptyMap()): Res {
        if (!url.startsWith("https://")) return Res(0, "", T("adresse refusée"))
        return try {
            val c = open(url, headers)
            try {
                val status = c.responseCode
                val stream = if (status >= 400) c.errorStream else c.inputStream
                val out = ByteArrayOutputStream()
                stream?.use { s ->
                    val buf = ByteArray(32 * 1024)
                    while (true) {
                        val n = s.read(buf)
                        if (n < 0) break
                        out.write(buf, 0, n)
                        if (out.size() > 8 * 1024 * 1024) return Res(0, "", T("réponse trop grande"))
                    }
                }
                Res(status, out.toString("UTF-8"), null)
            } finally {
                c.disconnect()
            }
        } catch (e: Exception) {
            Res(0, "", T("serveur injoignable (connexion Internet ?)"))
        }
    }

    /** Télécharge un fichier en calculant son empreinte SHA-256 au passage. Renvoie l'empreinte (hex) ou null. */
    fun download(url: String, dest: File, max: Long, progress: (Long, Long) -> Unit): String? {
        if (!url.startsWith("https://")) return null
        return try {
            val c = open(url, mapOf("Accept" to "application/octet-stream"))
            try {
                if (c.responseCode != 200) return null
                val total = c.contentLengthLong
                val md = MessageDigest.getInstance("SHA-256")
                var done = 0L
                dest.parentFile?.mkdirs()
                c.inputStream.use { input ->
                    dest.outputStream().use { out ->
                        val buf = ByteArray(64 * 1024)
                        while (true) {
                            val n = input.read(buf)
                            if (n < 0) break
                            out.write(buf, 0, n)
                            md.update(buf, 0, n)
                            done += n
                            if (done > max) return null
                            progress(done, total)
                        }
                    }
                }
                md.digest().joinToString("") { "%02x".format(it) }
            } finally {
                c.disconnect()
            }
        } catch (_: Exception) {
            null
        }
    }
}
