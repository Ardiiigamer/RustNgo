package com.ardiiigamer.rustngo

/** Cœur commun à RustNgo pour Windows, compilé en Rust (android/rust) : blocage, scripts, sécurité. */
object Core {
    init {
        System.loadLibrary("rustngo_android")
    }

    @JvmStatic external fun nInit(dir: String, cookies: Boolean, rules: String): String
    @JvmStatic external fun nListsToFetch(dir: String, cookies: Boolean, force: Boolean): String
    @JvmStatic external fun nRebuild(dir: String, cookies: Boolean, rules: String): String

    /** null : laisser passer ; "" : bloquer ; "data:…" : remplacer par une ressource neutre. */
    @JvmStatic external fun nCheck(url: String, source: String, type: String): String?
    @JvmStatic external fun nIsAdPopup(url: String, opener: String): Boolean
    @JvmStatic external fun nEarlyScript(on: Boolean, allowJson: String): String
    @JvmStatic external fun nScriptlets(url: String): String?
    @JvmStatic external fun nCosmetic(url: String): String?
    @JvmStatic external fun nYoutubeScript(): String
    @JvmStatic external fun nSecurityScript(): String
    @JvmStatic external fun nAssess(url: String, report: String): String
    @JvmStatic external fun nToUrl(input: String, search: String): String
    @JvmStatic external fun nHost(url: String): String
}
