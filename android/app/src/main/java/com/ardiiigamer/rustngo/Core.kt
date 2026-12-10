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

    // mises à jour de l'appli (versions GitHub)
    @JvmStatic external fun nUpdateInfo(json: String, current: String): String
    @JvmStatic external fun nShaFromFile(text: String): String

    // page Vols : mêmes vérifications que sous Windows
    @JvmStatic external fun nVolsApiUrl(path: String, params: String): String
    @JvmStatic external fun nVolsValidToken(token: String): Boolean
    @JvmStatic external fun nVolsValidMarker(marker: String): Boolean
    @JvmStatic external fun nVolsTokenCheckUrl(): String
    @JvmStatic external fun nVolsSanitize(alerts: String): String
    @JvmStatic external fun nVolsRequests(alerts: String): String
    @JvmStatic external fun nVolsApply(alerts: String, results: String, now: Long): String
    @JvmStatic external fun nVolsSafeOpen(url: String): Boolean

    // traduction (pages et sous-titres) et scripts des pages, communs avec Windows
    @JvmStatic external fun nTrPrepare(texts: String): String
    @JvmStatic external fun nTrFinish(texts: String, bodies: String, spoken: Boolean): String
    @JvmStatic external fun nSubTexts(file: String): String
    @JvmStatic external fun nSubRebuild(file: String, out: String): String
    @JvmStatic external fun nPageScript(nonce: String, cfg: String): String
    @JvmStatic external fun nSubsScript(nonce: String): String
    @JvmStatic external fun nPageTrScript(): String
    @JvmStatic external fun nArticleScript(nonce: String, mode: String, prefs: String): String
    @JvmStatic external fun nLaterClean(json: String, now: Long): String
    @JvmStatic external fun nLaterHtml(json: String, savedOn: String): String

    // langue de l'interface (dictionnaires communs avec la version PC)
    @JvmStatic external fun nSetLang(setting: String, system: String): String
    @JvmStatic external fun nI18nDict(): String
    @JvmStatic external fun nI18nPage(html: String): String

    // synchronisation avec le PC (réseau local, chiffrée)
    @JvmStatic external fun nSyncNewId(): String
    @JvmStatic external fun nSyncDiscover(): String
    @JvmStatic external fun nSyncPairStart(addr: String, id: String, name: String): String
    @JvmStatic external fun nSyncPairFinish(h: Long, accept: Boolean): String
    @JvmStatic external fun nSyncRun(addr: String, id: String, key: String, payload: String): String
}
