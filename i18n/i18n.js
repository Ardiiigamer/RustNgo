// RustNgo : langue de l'interface. Les textes sont écrits en français dans le code ; ce petit moteur
// les remplace à l'affichage par leur traduction (dictionnaire injecté par RustNgo dans window.__L).
// Clés : texte français exact (espaces normalisés). Une clé avec « {} » est un modèle : chaque {}
// prend n'importe quel texte, lui-même traduit s'il est connu ; la traduction y fait référence par
// {0}, {1}… (ou {} dans l'ordre).
(() => {
  'use strict';
  const L = window.__L || { lang: 'fr', d: {} };
  if (L.debug) window.addEventListener('error', (e) => { try { (window.ipc || (window.chrome && window.chrome.webview)).postMessage(JSON.stringify({ t: 'jsError', m: 'i18n: ' + e.message + ' @' + e.lineno + ':' + e.colno })); } catch (x) {} });
  const D = L.d || {};
  const norm = (s) => String(s).replace(/\s+/g, ' ').trim();
  const fill = (tpl, a) => (/\{\d\}/.test(tpl) ? tpl.replace(/\{(\d)\}/g, (m, i) => (a[i] == null ? '' : a[i])) : tpl.replace(/\{\}/g, () => (a.length ? a.shift() : '')));
  // modèles : les plus longs (les plus précis) d'abord
  const P = Object.keys(D)
    .filter((k) => k.includes('{}'))
    .sort((a, b) => b.replace(/\{\}/g, '').length - a.replace(/\{\}/g, '').length)
    .map((k) => [new RegExp('^' + k.split('{}').map((x) => x.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('([\\s\\S]*?)') + '$'), D[k]]);
  const cache = new Map();
  const sentence = (g) => (String(g).match(/(^|[\s'’])(le|la|les|des|du|de|dans|cet|cette|ce|pour|avec|sur|une|un|et|est|pas|ne|tu|ton|ta|tes|qui|que|au|aux|en|à)(?=[\s'’]|$)/gi) || []).length >= 2;
  function tr(s, depth) {
    const k = norm(s);
    if (!k) return null;
    if (Object.prototype.hasOwnProperty.call(D, k)) return D[k];
    if (cache.has(k)) return cache.get(k);
    let out = null;
    if ((depth || 0) < 8) {
      for (const [re, v] of P) {
        const m = k.match(re);
        if (!m) continue;
        // une partie variable qui est elle-même une phrase française non traduite : ce modèle ne convient pas
        let ok = true;
        const parts = m.slice(1).map((g) => {
          const t = tr(g, (depth || 0) + 1);
          if (t == null && sentence(g)) ok = false;
          return t == null ? g : t;
        });
        if (ok) { out = fill(v, parts); break; }
      }
    }
    if (cache.size > 2000) cache.clear();
    cache.set(k, out);
    return out;
  }
  // pour le code : T('Texte {}', valeur)
  window.T = (s, ...a) => { const t = L.lang === 'fr' ? null : tr(s.includes('{}') ? s : s); return t == null ? fill(s, a) : (a.length ? fill(t, a) : t); };
  window.__tr = (s) => { const t = L.lang === 'fr' ? null : tr(s); return t == null ? s : t; };
  if (L.lang === 'fr') return;
  document.documentElement.lang = L.lang === 'zh' ? 'zh-CN' : L.lang;
  const ATTRS = ['title', 'placeholder', 'aria-label', 'alt'];
  const missing = new Set();
  const frenchy = (s) => /[éèêàùçôîâû«»’]|\b(le|la|les|des|une|pour|avec|dans|sur|pas|est|ce|cette|aux|tu|ton)\b/i.test(s);
  const done = new WeakMap();
  const SKIP = { SCRIPT: 1, STYLE: 1, TEXTAREA: 1, CODE: 1, PRE: 1 };
  function text(node) {
    const v = node.nodeValue;
    const par = node.parentNode;
    // jamais le code des scripts ni les textes saisis ; les longs textes ne sont pas des libellés
    if (!par || SKIP[par.nodeName] || par.isContentEditable || v.length > 3000) return;
    if (done.get(node) === v) return;
    const t = tr(v);
    if (t != null && t !== norm(v)) {
      const lead = v.match(/^\s*/)[0], trail = v.match(/\s*$/)[0];
      node.nodeValue = lead + t + trail;
      done.set(node, node.nodeValue);
    } else {
      done.set(node, v);
      if (L.debug && t == null && frenchy(v)) missing.add(norm(v));
    }
  }
  function attrs(el) {
    for (const a of ATTRS) {
      const v = el.getAttribute(a);
      if (!v) continue;
      const t = tr(v);
      if (t != null && t !== norm(v)) el.setAttribute(a, t);
      else if (L.debug && t == null && frenchy(v)) missing.add(norm(v));
    }
  }
  function walk(n) {
    if (n.nodeType === 3) return text(n);
    if (n.nodeType !== 1) return;
    const tag = n.tagName;
    if (SKIP[tag] || n.isContentEditable || n.getAttribute('translate') === 'no') return;
    attrs(n);
    if (tag === 'INPUT' && (n.type === 'button' || n.type === 'submit') && n.value) { const t = tr(n.value); if (t != null) n.value = t; }
    for (let c = n.firstChild; c; c = c.nextSibling) walk(c);
  }
  let busy = false;
  const obs = new MutationObserver((ms) => {
    if (busy) return;
    busy = true;
    try {
      for (const m of ms) {
        if (m.type === 'characterData') text(m.target);
        else if (m.type === 'attributes') attrs(m.target);
        else for (const n of m.addedNodes) walk(n);
      }
    } finally { busy = false; }
    report();
  });
  let rt = 0;
  function report() {
    if (!L.debug || !missing.size) return;
    clearTimeout(rt);
    rt = setTimeout(() => {
      const list = [...missing];
      missing.clear();
      try { (window.ipc || (window.chrome && window.chrome.webview)).postMessage(JSON.stringify({ t: 'i18nMissing', list })); } catch (e) {}
    }, 400);
  }
  function start() {
    walk(document.documentElement);
    if (document.title) { const t = tr(document.title); if (t != null) document.title = t; }
    obs.observe(document.documentElement, { childList: true, subtree: true, characterData: true, attributes: true, attributeFilter: ATTRS });
    report();
  }
  if (document.documentElement) start(); else document.addEventListener('DOMContentLoaded', start);
})();
