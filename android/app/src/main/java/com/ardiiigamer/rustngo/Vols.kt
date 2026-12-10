package com.ardiiigamer.rustngo

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Chiffrement avec une clé gardée par Android (Keystore) : la clé Travelpayouts n'est jamais écrite en clair. */
object Secret {
    private const val ALIAS = "rustngo-vols"

    private fun key(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        gen.init(
            KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build()
        )
        return gen.generateKey()
    }

    fun protect(s: String): String? = try {
        val c = Cipher.getInstance("AES/GCM/NoPadding")
        c.init(Cipher.ENCRYPT_MODE, key())
        Base64.encodeToString(c.iv + c.doFinal(s.toByteArray()), Base64.NO_WRAP)
    } catch (_: Exception) {
        null
    }

    fun unprotect(b64: String): String? = try {
        val all = Base64.decode(b64, Base64.NO_WRAP)
        val c = Cipher.getInstance("AES/GCM/NoPadding")
        c.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, all, 0, 12))
        String(c.doFinal(all, 12, all.size - 12))
    } catch (_: Exception) {
        null
    }
}

/** Données de la page Vols : clé (chiffrée), identifiant partenaire, alertes de prix. */
class VolsStore(ctx: Context) {
    private val p = ctx.getSharedPreferences("vols", Context.MODE_PRIVATE)
    var token: String = p.getString("token", null)?.let { Secret.unprotect(it) } ?: ""
        private set
    var marker: String
        get() = p.getString("marker", "") ?: ""
        set(v) = p.edit().putString("marker", v).apply()
    /** numéro du projet Travelpayouts (« trs ») : avec l'identifiant, liens partenaires officiels */
    var trs: String
        get() = p.getString("trs", "") ?: ""
        set(v) = p.edit().putString("trs", v).apply()
    var alerts: String
        get() = p.getString("alerts", "[]") ?: "[]"
        set(v) = p.edit().putString("alerts", v).apply()
    var checked: Long
        get() = p.getLong("checked", 0)
        set(v) = p.edit().putLong("checked", v).apply()

    fun setToken(t: String) {
        token = t
        if (t.isEmpty()) p.edit().remove("token").apply()
        else Secret.protect(t)?.let { p.edit().putString("token", it).apply() }
    }

    fun alertCount() = try { JSONArray(alerts).length() } catch (_: Exception) { 0 }

    /** Ce que la page peut savoir : la clé elle-même n'en sort jamais. */
    fun public(): JSONObject = JSONObject().put("hasToken", token.isNotEmpty()).put("marker", marker).put("trs", trs)
        .put("alerts", try { JSONArray(alerts) } catch (_: Exception) { JSONArray() }).put("checked", checked)

    /** Vérification des alertes toutes les 6 heures, comme sous Windows. */
    fun due(now: Long) = token.isNotEmpty() && alertCount() > 0 && now - checked >= 6 * 3600 * 1000L
}
