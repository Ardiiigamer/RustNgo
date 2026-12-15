// RustNgo - module anti-pubs YouTube (injecté uniquement quand le bloqueur est actif)
(() => {
  if (!/(^|\.)youtube\.com$/.test(location.hostname) || window.__rustngoYT) return;
  window.__rustngoYT = true;

  // 1) Retire les champs publicitaires des réponses du lecteur avant que YouTube ne les lise.
  //    Les listes de uBlock Origin font le gros du travail (scriptlets) ; ceci reste le filet quand
  //    elles ne sont pas encore téléchargées. « adBreakHeartbeatParams » est gardé : sans lui, YouTube
  //    conclut à un bloqueur et coupe la lecture. Fonctions remplacées par des Proxy : elles gardent
  //    l'aspect des fonctions d'origine pour un script qui les inspecte.
  const AD_KEYS = ['adPlacements', 'adSlots', 'playerAds'];
  const prune = (o) => {
    if (!o || typeof o !== 'object') return o;
    for (const k of AD_KEYS) if (k in o) { try { delete o[k]; } catch (e) {} }
    if (o.playerResponse) prune(o.playerResponse);
    if (Array.isArray(o)) o.forEach((x) => x && x.playerResponse && prune(x.playerResponse));
    return o;
  };
  JSON.parse = new Proxy(JSON.parse, {
    apply(t, self, args) {
      const r = Reflect.apply(t, self, args);
      try { prune(r); } catch (e) {}
      return r;
    },
  });
  Response.prototype.json = new Proxy(Response.prototype.json, {
    apply(t, self, args) {
      return Reflect.apply(t, self, args).then((r) => { try { prune(r); } catch (e) {} return r; });
    },
  });
  // « var ytInitialPlayerResponse = {…} » dans la page : seulement si une règle ne s'en occupe pas déjà
  if (!Object.getOwnPropertyDescriptor(window, 'ytInitialPlayerResponse')) {
    let ipr;
    try {
      Object.defineProperty(window, 'ytInitialPlayerResponse', {
        configurable: true,
        get() { return ipr; },
        set(v) { ipr = prune(v); },
      });
    } catch (e) {}
  }

  // 2) Filet de sécurité : si une pub passe quand même, on la saute.
  let changed = null;
  const tick = () => {
    if (document.hidden) return;
    const p = document.querySelector('.html5-video-player');
    if (!p) return;
    const v = p.querySelector('video');
    if (p.classList.contains('ad-showing') || p.classList.contains('ad-interrupting')) {
      if (v) {
        if (!changed) changed = { muted: v.muted };
        v.muted = true;
        if (isFinite(v.duration) && v.duration > 0) v.currentTime = v.duration;
        v.playbackRate = 16;
      }
      const b = document.querySelector('.ytp-skip-ad-button, .ytp-ad-skip-button, .ytp-ad-skip-button-modern, .ytp-ad-skip-button-container button');
      if (b) b.click();
    } else if (changed && v) {
      v.muted = changed.muted;
      v.playbackRate = 1;
      changed = null;
    }
  };
  setInterval(tick, 400);

  // 3) Masque les emplacements publicitaires de la page.
  const css = `ytd-ad-slot-renderer, ytd-in-feed-ad-layout-renderer, ytd-banner-promo-renderer,
    #masthead-ad, ytd-promoted-sparkles-web-renderer, ytd-promoted-video-renderer,
    ytd-display-ad-renderer, ytd-companion-slot-renderer, #player-ads, .ytd-merch-shelf-renderer,
    ytd-rich-item-renderer:has(ytd-ad-slot-renderer), ytd-engagement-panel-section-list-renderer[target-id="engagement-panel-ads"],
    .ytp-ad-overlay-container, .ytp-ad-message-container { display: none !important; }`;
  const add = () => {
    const s = document.createElement('style');
    s.textContent = css;
    (document.head || document.documentElement).appendChild(s);
  };
  if (document.documentElement) add(); else document.addEventListener('DOMContentLoaded', add);
})();
