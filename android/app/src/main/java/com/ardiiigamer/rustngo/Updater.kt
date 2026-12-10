package com.ardiiigamer.rustngo

import android.app.Activity
import android.app.AlertDialog
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import android.widget.Toast
import org.json.JSONObject
import java.io.File

/**
 * Mises à jour de l'appli depuis les versions publiées sur GitHub : même règle que sous Windows,
 * l'APK n'est installé que si son empreinte SHA-256 est celle annoncée par GitHub.
 * Android demande toujours de confirmer l'installation.
 */
object Updater {
    private const val API = "https://api.github.com/repos/Ardiiigamer/RustNgo/releases/latest"
    private val ui = Handler(Looper.getMainLooper())

    fun currentVersion(ctx: Context): String = try {
        ctx.packageManager.getPackageInfo(ctx.packageName, 0).versionName ?: ""
    } catch (_: Exception) {
        ""
    }

    /** Cherche une version plus récente (en arrière-plan). `done(info, erreur)` sur le fil de l'interface. */
    fun check(ctx: Context, done: (JSONObject?, String?) -> Unit) {
        val current = currentVersion(ctx)
        Thread {
            val r = Net.get(API, mapOf("Accept" to "application/vnd.github+json"))
            val (info, err) = when {
                r.status == 200 -> Core.nUpdateInfo(r.body, current).let { if (it.isEmpty()) null to null else JSONObject(it) to null }
                r.status == 404 -> null to null
                r.status == 0 -> null to (r.error ?: T("connexion impossible"))
                else -> null to T("GitHub a répondu ${r.status}")
            }
            ui.post { done(info, err) }
        }.start()
    }

    /** Propose la version trouvée ; « Plus tard » ne la repropose plus automatiquement. */
    fun offer(a: Activity, info: JSONObject, settings: Settings) {
        if (a.isFinishing) return
        val v = info.optString("version")
        AlertDialog.Builder(a)
            .setTitle(T("RustNgo $v est disponible"))
            .setMessage(T("Tu as la version ${currentVersion(a)}. L'appli sera téléchargée depuis GitHub, vérifiée, puis Android te demandera de confirmer l'installation."))
            .setPositiveButton(T("Mettre à jour")) { _, _ -> install(a, info) }
            .setNegativeButton(T("Plus tard")) { _, _ -> settings.skippedVersion = v }
            .show()
    }

    fun install(a: Activity, info: JSONObject) {
        if (Build.VERSION.SDK_INT >= 26 && !a.packageManager.canRequestPackageInstalls()) {
            AlertDialog.Builder(a)
                .setTitle(T("Autoriser RustNgo à installer ses mises à jour"))
                .setMessage(T("Android demande ton accord une fois : active « Autoriser depuis cette source » pour RustNgo, reviens, puis relance la mise à jour depuis les réglages."))
                .setPositiveButton(T("Ouvrir le réglage")) { _, _ ->
                    try {
                        a.startActivity(Intent(android.provider.Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + a.packageName)))
                    } catch (_: Exception) {
                    }
                }
                .setNegativeButton(T("Annuler"), null)
                .show()
            return
        }
        val bar = ProgressBar(a, null, android.R.attr.progressBarStyleHorizontal).apply { max = 1000; isIndeterminate = true }
        val label = TextView(a).apply { text = T("Téléchargement…"); setPadding(0, 0, 0, 16) }
        val box = LinearLayout(a).apply {
            orientation = LinearLayout.VERTICAL
            val p = (20 * a.resources.displayMetrics.density).toInt()
            setPadding(p, p, p, p / 2)
            addView(label)
            addView(bar)
        }
        val dlg = AlertDialog.Builder(a).setTitle("RustNgo ${info.optString("version")}").setView(box).setCancelable(false).show()
        val dir = File(a.cacheDir, "maj").apply { deleteRecursively(); mkdirs() }
        val apk = File(dir, "RustNgo.apk")
        Thread {
            val expected = info.optString("digest").takeIf { it.length == 64 }
                ?: info.optString("shaUrl").takeIf { it.startsWith("https://") }?.let { u -> Net.get(u, mapOf("Accept" to "text/plain")).takeIf { it.status == 200 }?.let { Core.nShaFromFile(it.body) } }?.takeIf { it.length == 64 }
            val got = if (expected == null) null else Net.download(info.optString("url"), apk, 300L * 1024 * 1024) { done, total ->
                ui.post {
                    if (total > 0) {
                        bar.isIndeterminate = false
                        bar.progress = (done * 1000 / total).toInt()
                        label.text = T("Téléchargement… {} / {} Mo", done / (1024 * 1024), total / (1024 * 1024))
                    }
                }
            }
            val okHeader = try { apk.inputStream().use { val b = ByteArray(2); it.read(b) == 2 && b[0] == 'P'.code.toByte() && b[1] == 'K'.code.toByte() } } catch (_: Exception) { false }
            val error = when {
                expected == null -> T("GitHub n'annonce pas d'empreinte pour cette version : installation refusée par prudence.")
                got == null -> T("Téléchargement interrompu. Réessaie plus tard.")
                !got.equals(expected, true) || !okHeader || apk.length() < 1_000_000 -> T("Le fichier reçu ne correspond pas à celui publié : installation refusée.")
                else -> null
            }
            ui.post {
                dlg.dismiss()
                if (error != null) {
                    apk.delete()
                    AlertDialog.Builder(a).setTitle(T("Mise à jour impossible")).setMessage(error).setPositiveButton("OK", null).show()
                } else {
                    commit(a, apk)
                }
            }
        }.start()
    }

    private fun commit(ctx: Context, apk: File) {
        try {
            val pi = ctx.packageManager.packageInstaller
            val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply { setAppPackageName(ctx.packageName) }
            val id = pi.createSession(params)
            pi.openSession(id).use { s ->
                s.openWrite("RustNgo.apk", 0, apk.length()).use { out ->
                    apk.inputStream().use { it.copyTo(out) }
                    s.fsync(out)
                }
                val flags = PendingIntent.FLAG_UPDATE_CURRENT or (if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0)
                val pending = PendingIntent.getBroadcast(ctx, id, Intent(ctx, InstallReceiver::class.java).setPackage(ctx.packageName), flags)
                s.commit(pending.intentSender)
            }
        } catch (e: Exception) {
            Toast.makeText(ctx, T("Installation impossible : ${e.message ?: "erreur inconnue"}"), Toast.LENGTH_LONG).show()
        }
    }
}

/** Réponse de l'installateur d'Android : demande de confirmation, puis résultat. */
class InstallReceiver : BroadcastReceiver() {
    override fun onReceive(ctx: Context, intent: Intent) {
        I18n.init(ctx)
        when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                val confirm: Intent? = if (Build.VERSION.SDK_INT >= 33) intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
                else @Suppress("DEPRECATION") intent.getParcelableExtra(Intent.EXTRA_INTENT)
                confirm?.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                try {
                    if (confirm != null) ctx.startActivity(confirm)
                } catch (_: Exception) {
                }
            }
            PackageInstaller.STATUS_SUCCESS -> {}
            PackageInstaller.STATUS_FAILURE_ABORTED -> Toast.makeText(ctx, T("Mise à jour annulée"), Toast.LENGTH_SHORT).show()
            PackageInstaller.STATUS_FAILURE_CONFLICT, PackageInstaller.STATUS_FAILURE_INCOMPATIBLE ->
                Toast.makeText(ctx, T("Cette version n'est pas signée comme celle installée : télécharge-la depuis GitHub et réinstalle RustNgo."), Toast.LENGTH_LONG).show()
            else -> Toast.makeText(ctx, T("Installation impossible : ${intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE) ?: "erreur inconnue"}"), Toast.LENGTH_LONG).show()
        }
    }
}
