// RustNgo - garde anti-pubs installée AVANT tout script de la page (même au tout premier chargement).
(() => {
  if (window.__rngGuard) return;
  window.__rngGuard = true;
  const OFF = __RNG_OFF__;
  const ALLOW = __RNG_ALLOW__;
  if (OFF) return;
  const host = location.hostname.replace(/^www\./, '');
  if (ALLOW.some((a) => host === a || host.endsWith('.' + a))) return;
  // Régies « in-page push » / pop-under à domaines aléatoires (Monetag, PropellerAds, Adsterra…)
  const BAD = /^https?:\/\/[a-z0-9-]{4,30}\.[a-z]{2,12}\/(?:tag\.min\.js|sw\.js|ntfc\.php|pfe\/current\/|(?:4|5|7|10|14)\/(?:\d{6,9}|[0-9a-f]{32})(?:[/?]|$))/i;
  const site = (h) => {
    const p = String(h || '').toLowerCase().replace(/^www\./, '').split('.');
    const n = p.length > 2 && /^(co|com|org|net|gouv|ac|gv)$/.test(p[p.length - 2]) ? 3 : 2;
    return p.slice(-n).join('.');
  };
  const me = site(location.hostname);
  const third = (src) => { try { return site(new URL(src, location.href).hostname) !== me; } catch (e) { return false; } };
  const bad = (el) => {
    try {
      if (!el || el.nodeType !== 1 || el.tagName !== 'SCRIPT') return false;
      const src = el.src || el.getAttribute('src') || '';
      if (!src || !third(src)) return false;
      return BAD.test(src) || el.hasAttribute('data-zone');
    } catch (e) { return false; }
  };
  const wrap = (proto, name, pick) => {
    const orig = proto[name];
    if (typeof orig !== 'function') return;
    proto[name] = function () {
      const nodes = pick(arguments);
      if (nodes.some(bad)) return nodes[0];
      return orig.apply(this, arguments);
    };
  };
  wrap(Node.prototype, 'appendChild', (a) => [a[0]]);
  wrap(Node.prototype, 'insertBefore', (a) => [a[0]]);
  wrap(Element.prototype, 'append', (a) => Array.from(a));
  wrap(Element.prototype, 'prepend', (a) => Array.from(a));
  wrap(Element.prototype, 'after', (a) => Array.from(a));
  wrap(Element.prototype, 'before', (a) => Array.from(a));
  // Scripts écrits directement dans le HTML
  try {
    new MutationObserver((ms) => {
      for (const m of ms) for (const n of m.addedNodes) if (bad(n)) { n.type = 'text/plain'; n.remove(); }
    }).observe(document, { childList: true, subtree: true });
  } catch (e) {}
})();
