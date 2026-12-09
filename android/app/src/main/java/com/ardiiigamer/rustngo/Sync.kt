package com.ardiiigamer.rustngo

import android.content.Context
import android.os.Build
import android.provider.Settings as SysSettings

/**
 * Association avec RustNgo sur le PC (synchronisation par le réseau local, voir rustngo::sync).
 * La clé d'association est chiffrée par le coffre-fort du téléphone (Android Keystore).
 */
class SyncStore(private val ctx: Context) {
    private val p = ctx.getSharedPreferences("synchro", Context.MODE_PRIVATE)

    /** Identifiant aléatoire de ce téléphone (sans lien avec le matériel). */
    val deviceId: String
        get() {
            val id = p.getString("id", "") ?: ""
            if (id.length == 32) return id
            val n = Core.nSyncNewId()
            p.edit().putString("id", n).apply()
            return n
        }

    /** Nom affiché sur le PC (celui donné au téléphone dans ses réglages, sinon le modèle). */
    val deviceName: String
        get() = (try { SysSettings.Global.getString(ctx.contentResolver, "device_name") } catch (_: Exception) { null })
            ?.takeIf { it.isNotBlank() } ?: "${Build.MANUFACTURER.replaceFirstChar { it.uppercase() }} ${Build.MODEL}".trim()

    var pcId: String
        get() = p.getString("pcId", "") ?: ""
        set(v) = p.edit().putString("pcId", v).apply()
    var pcName: String
        get() = p.getString("pcName", "") ?: ""
        set(v) = p.edit().putString("pcName", v).apply()
    /** adresse du PC sur le Wi-Fi (« 192.168.1.20:47821 ») */
    var addr: String
        get() = p.getString("addr", "") ?: ""
        set(v) = p.edit().putString("addr", v).apply()
    var lastSync: Long
        get() = p.getLong("lastSync", 0)
        set(v) = p.edit().putLong("lastSync", v).apply()
    var lastTry: Long
        get() = p.getLong("lastTry", 0)
        set(v) = p.edit().putLong("lastTry", v).apply()
    /** onglets ouverts sur le PC lors de la dernière synchronisation (JSON) */
    var pcTabs: String
        get() = p.getString("pcTabs", "[]") ?: "[]"
        set(v) = p.edit().putString("pcTabs", v).apply()
    var pcTabsTs: Long
        get() = p.getLong("pcTabsTs", 0)
        set(v) = p.edit().putLong("pcTabsTs", v).apply()

    var key: String?
        get() = p.getString("key", null)?.let { Secret.unprotect(it) }
        set(v) {
            if (v == null) {
                p.edit().remove("key").apply()
            } else {
                Secret.protect(v)?.let { p.edit().putString("key", it).apply() }
            }
        }

    val hasKey: Boolean get() = p.contains("key")
    val paired: Boolean get() = pcId.isNotEmpty() && hasKey

    fun forget() {
        p.edit().remove("pcId").remove("pcName").remove("addr").remove("key").remove("lastSync").remove("lastTry").remove("pcTabs").remove("pcTabsTs").apply()
    }
}
