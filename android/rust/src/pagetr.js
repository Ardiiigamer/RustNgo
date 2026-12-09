// RustNgo (Android) : traduction du texte de la page en français.
// L'appli demande les textes par lots (collect), les traduit, puis les remet en place (apply).
// Les textes ajoutés ensuite (défilement infini) sont pris au lot suivant. toggle : original / traduit.
(() => {
  'use strict';
  if (window.__rngPageTr) return;
  const SKIP = new Set(['SCRIPT', 'STYLE', 'NOSCRIPT', 'CODE', 'PRE', 'TEXTAREA', 'INPUT', 'SELECT', 'OPTION', 'SVG', 'MATH', 'KBD', 'SAMP', 'TEMPLATE']);
  const items = new Map();
  const pending = new Map();
  const seen = new WeakSet();
  let seq = 0, batch = 0, on = true;
  const wanted = (s) => s.trim().length > 1 && /\p{L}/u.test(s);
  const gather = (maxChars) => {
    const root = document.body || document.documentElement;
    if (!root) return null;
    const texts = [], ids = [];
    let chars = 0;
    const w = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
      acceptNode(n) {
        const p = n.parentElement;
        if (!p || seen.has(n) || SKIP.has(p.tagName)) return NodeFilter.FILTER_REJECT;
        if (p.closest('[contenteditable=""],[contenteditable="true"],[translate="no"],.notranslate')) return NodeFilter.FILTER_REJECT;
        return wanted(n.nodeValue) ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_REJECT;
      },
    });
    let n;
    while ((n = w.nextNode())) {
      const t = n.nodeValue.trim().slice(0, 3000);
      if (texts.length && chars + t.length > maxChars) break;
      seen.add(n);
      const id = ++seq;
      items.set(id, { node: n, orig: n.nodeValue, fr: null });
      ids.push(id);
      texts.push(t);
      chars += t.length;
      if (texts.length >= 120) break;
    }
    if (!texts.length) return null;
    const b = ++batch;
    pending.set(b, ids);
    return { id: b, texts };
  };
  window.__rngPageTr = Object.freeze({
    collect: () => (on ? gather(6000) : null),
    apply: (b, fr) => {
      const ids = pending.get(b);
      pending.delete(b);
      if (!ids || !Array.isArray(fr)) return;
      ids.forEach((id, i) => {
        const it = items.get(id);
        const t = fr[i];
        if (!it || typeof t !== 'string' || !t) return;
        const lead = /^\s*/.exec(it.orig)[0], tail = /\s*$/.exec(it.orig)[0];
        it.fr = lead + t + tail;
        if (on) it.node.nodeValue = it.fr;
      });
    },
    toggle: (v) => {
      on = !!v;
      for (const it of items.values()) if (it.fr) it.node.nodeValue = on ? it.fr : it.orig;
      return on;
    },
  });
})();
