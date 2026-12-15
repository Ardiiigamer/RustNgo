// RustNgo : script de performance injecté dans chaque page (et ses cadres).
// 1. Vidéos : si la carte graphique ne décode pas l'AV1 (ou le VP9) elle-même, les sites
//    (YouTube…) reçoivent une réponse « non pris en charge » et choisissent un format que la carte
//    décode : beaucoup moins de processeur, de chauffe et de batterie.
// 2. Navigation instantanée : la page suivante est préparée quand la souris reste sur un lien
//    du même site (règles de préchargement de Chromium), et la connexion vers un autre site
//    est ouverte d'avance au survol.
(() => {
  'use strict';
  const CFG = __PERF__;
  try {
    if (CFG.noAv1 || CFG.noVp9) {
      const bad = (t) => {
        t = String(t || '').toLowerCase();
        return (CFG.noAv1 && /av01|(^|[^a-z0-9])av1([^a-z0-9]|$)/.test(t)) || (CFG.noVp9 && /vp0?9/.test(t));
      };
      const wrap = (obj, name, deny) => {
        if (!obj || typeof obj[name] !== 'function') return;
        const orig = obj[name];
        const f = function (t) { return bad(t) ? deny : orig.apply(this, arguments); };
        try { Object.defineProperty(f, 'toString', { value: () => Function.prototype.toString.call(orig) }); } catch (e) {}
        try { obj[name] = f; } catch (e) {}
      };
      if (window.MediaSource) wrap(window.MediaSource, 'isTypeSupported', false);
      if (window.ManagedMediaSource) wrap(window.ManagedMediaSource, 'isTypeSupported', false);
      if (window.HTMLMediaElement) wrap(HTMLMediaElement.prototype, 'canPlayType', '');
      const mc = navigator.mediaCapabilities;
      if (mc && typeof mc.decodingInfo === 'function') {
        const d = mc.decodingInfo.bind(mc);
        mc.decodingInfo = (c) => (bad(c && c.video && c.video.contentType)
          ? Promise.resolve({ supported: false, smooth: false, powerEfficient: false })
          : d(c));
      }
    }
  } catch (e) {}
  if (!CFG.preload || window.top !== window || !/^https?:$/.test(location.protocol)) return;
  const start = () => {
    try {
      if (HTMLScriptElement.supports && HTMLScriptElement.supports('speculationrules') && !document.querySelector('script[type="speculationrules"]')) {
        const s = document.createElement('script');
        s.type = 'speculationrules';
        // pages à « Trusted Types » (YouTube…) : le texte d'un script passe par une règle, sinon il est refusé
        const asScript = (t) => {
          try {
            if (window.trustedTypes && window.trustedTypes.createPolicy) {
              return window.trustedTypes.createPolicy('rng-' + Math.random().toString(36).slice(2, 8), { createScript: (x) => x }).createScript(t);
            }
          } catch (e) {}
          return t;
        };
        s.text = asScript(JSON.stringify({
          prefetch: [{
            source: 'document',
            where: { and: [
              { href_matches: '/*' },
              { not: { href_matches: ['/*logout*', '/*logoff*', '/*signout*', '/*sign-out*', '/*deconnexion*', '/*disconnect*', '/*delete*', '/*remove*', '/*unsubscribe*', '/*cart*', '/*panier*', '/*checkout*'] } },
              { not: { selector_matches: '[rel~="nofollow"], [download], [data-no-prefetch]' } },
            ] },
            eagerness: 'moderate',
          }],
        }));
        (document.head || document.documentElement).appendChild(s);
      }
    } catch (e) {}
    const seen = new Set([location.origin]);
    document.addEventListener('pointerover', (e) => {
      const a = e.target && e.target.closest ? e.target.closest('a[href]') : null;
      if (!a || seen.size > 40) return;
      let o;
      try { o = new URL(a.href, location.href).origin; } catch (_) { return; }
      if (seen.has(o) || !/^https?:/.test(o)) return;
      seen.add(o);
      const l = document.createElement('link');
      l.rel = 'preconnect';
      l.href = o;
      (document.head || document.documentElement).appendChild(l);
    }, { passive: true, capture: true });
  };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start, { once: true });
  else start();
})();
