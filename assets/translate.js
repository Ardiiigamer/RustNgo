// RustNgo : sous-titres des vidéos traduits en français.
// Présent dans tous les cadres de la page (les lecteurs vidéo sont souvent dans des cadres).
// Trois prises, du plus propre au plus général :
//  1. fichiers de sous-titres (.vtt, .srt, .ass) chargés par le lecteur : traduits avant qu'il les reçoive,
//     il affiche alors lui-même du français, avec son propre style (même les sous-titres dessinés) ;
//  2. pistes de sous-titres de la vidéo : une piste « Français (RustNgo) » prend la place de l'originale ;
//  3. sous-titres écrits dans la page par le lecteur (YouTube, JW Player, Video.js…) : remplacés au vol.
//     Sur YouTube, la traduction automatique du lecteur est choisie quand elle existe.
// Les cadres passent par la page principale pour parler à RustNgo.
(() => {
  'use strict';
  if (window.__rngTr) return;
  const N = '__TRNONCE__';
  const CFG = __TRCFG__;
  // textes dans la langue de l'interface (dictionnaire joint par RustNgo)
  const __D = typeof __I18N__ === 'object' ? __I18N__ : {};
  const _t = (s, ...a) => { let i = 0; return (__D[s] || s).replace(/\{(\d?)\}/g, (m, n) => { const v = n === '' ? a[i++] : a[+n]; return v == null ? '' : v; }); };
  // langue des sous-titres traduits (celle de l'interface)
  const TL = (typeof CFG === 'object' && CFG.tl) || 'fr';
  const TLRE = new RegExp('^' + TL.slice(0, 2), 'i');
  const IS_TOP = window.top === window;
  const S = { on: !!CFG.subs };
  const FR = new Set(); // textes écrits par RustNgo (déjà en français)
  const cache = new Map(); // texte d'origine → traduction (null : garder l'original)
  // références d'origine : la page peut remplacer ces fonctions ensuite
  const oFetch = window.fetch;
  const oOpen = XMLHttpRequest.prototype.open;
  const oSend = XMLHttpRequest.prototype.send;
  const addL = EventTarget.prototype.addEventListener;
  const wv = IS_TOP && window.chrome && window.chrome.webview;

  /* ---------- pont vers RustNgo ---------- */
  let seq = 1;
  const pending = new Map();
  const relay = new Map();
  const toApp = (id, op, body) => {
    try { wv.postMessage('{"rng":"tr",' + JSON.stringify(Object.assign({ n: N, id, op }, body)).slice(1)); } catch (e) {}
  };
  function bridge(op, body, timeout) {
    return new Promise((resolve) => {
      const id = seq++;
      const t = setTimeout(() => { pending.delete(id); resolve(null); }, timeout || 15000);
      pending.set(id, (r) => { clearTimeout(t); resolve(r); });
      if (IS_TOP) { if (wv) toApp(id, op, body); else resolve(null); }
      else { try { window.top.postMessage({ rngtr: N, q: { id, op, body } }, '*'); } catch (e) { resolve(null); } }
    });
  }
  if (IS_TOP && wv) {
    wv.addEventListener('message', (e) => {
      const d = e.data;
      if (typeof d !== 'string' || !d.startsWith('{"rng":"tr"')) return;
      let r;
      try { r = JSON.parse(d); } catch (_) { return; }
      const rel = relay.get(r.id);
      if (rel) {
        relay.delete(r.id);
        try { rel.src.postMessage({ rngtr: N, a: { id: rel.id, r } }, '*'); } catch (_) {}
        return;
      }
      const f = pending.get(r.id);
      if (f) { pending.delete(r.id); f(r); }
    });
  }
  addL.call(window, 'message', (e) => {
    const d = e.data;
    if (!d || typeof d !== 'object' || d.rngtr !== N) return;
    if (d.q) {
      if (!IS_TOP || !wv || !e.source) return;
      const id = seq++;
      relay.set(id, { src: e.source, id: d.q.id });
      setTimeout(() => relay.delete(id), 60000);
      const op = d.q.op === 'file' ? 'file' : 'texts';
      toApp(id, op, d.q.body || {});
    } else if (d.a) {
      const f = pending.get(d.a.id);
      if (f) { pending.delete(d.a.id); f(d.a.r); }
    } else if (d.cmd === 'subs') {
      setSubs(!!d.on);
    } else if (d.cmd === 'relang') {
      relang();
    }
  }, true);

  /* ---------- traduction de répliques (regroupées, gardées en mémoire) ---------- */
  const waiting = new Map();
  let batch = [];
  let timer = 0;
  function tr(text) {
    text = String(text || '').replace(/\s+/g, ' ').trim();
    if (!text || FR.has(text) || !/\p{L}{2}/u.test(text)) return Promise.resolve(null);
    if (cache.has(text)) return Promise.resolve(cache.get(text));
    return new Promise((res) => {
      if (waiting.has(text)) { waiting.get(text).push(res); return; }
      waiting.set(text, [res]);
      batch.push(text);
      if (!timer) timer = setTimeout(flush, 25);
    });
  }
  async function flush() {
    timer = 0;
    const texts = batch.splice(0, 80);
    if (batch.length) timer = setTimeout(flush, 25);
    if (!texts.length) return;
    const r = await bridge('texts', { texts, spoken: true }, 20000);
    texts.forEach((t, i) => {
      const fr = r && r.ok && r.out ? r.out[i] || null : null;
      if (r && r.ok) { cache.set(t, fr); if (fr) FR.add(fr); }
      const ws = waiting.get(t) || [];
      waiting.delete(t);
      ws.forEach((f) => f(fr));
    });
  }

  /* ---------- 1. fichiers de sous-titres ---------- */
  const SUBURL = /\.(vtt|webvtt|srt|ass|ssa)(\?|#|$)/i;
  const SUBCT = /text\/vtt|x-subrip|x-ssa|x-ass|subtitle/i;
  const looksSub = (t) => /^﻿?\s*WEBVTT/.test(t) || /-->/.test(t) || /\[Events\]/i.test(t);
  async function translateFile(text) {
    if (!S.on || !text || text.length > 3e6 || !looksSub(text)) return null;
    const r = await bridge('file', { text }, 60000);
    if (r && r.ok && r.text) { note(); return r.text; }
    return null;
  }
  const wrapped = function (input, init) {
    const p = oFetch.apply(this, arguments);
    if (!S.on) return p;
    let url = '';
    try { url = typeof input === 'string' ? input : (input && input.url) || String(input); } catch (_) {}
    return p.then(async (res) => {
      try {
        if (!res || !res.ok || res.type === 'opaque') return res;
        const ct = res.headers.get('content-type') || '';
        if (!SUBURL.test(url) && !SUBCT.test(ct)) return res;
        const text = await res.clone().text();
        const out = await translateFile(text);
        if (!out) return res;
        const h = new Headers(res.headers);
        h.delete('content-length');
        h.delete('content-encoding');
        const nr = new Response(out, { status: res.status, statusText: res.statusText, headers: h });
        try { Object.defineProperty(nr, 'url', { value: res.url }); } catch (_) {}
        return nr;
      } catch (_) {
        return res;
      }
    });
  };
  const native = (f, o) => { try { Object.defineProperty(f, 'toString', { value: () => Function.prototype.toString.call(o) }); } catch (_) {} return f; };
  try { window.fetch = native(wrapped, oFetch); } catch (_) {}
  XMLHttpRequest.prototype.open = native(function (m, u) {
    try { this.__rngU = String(u || ''); } catch (_) {}
    return oOpen.apply(this, arguments);
  }, oOpen);
  XMLHttpRequest.prototype.send = native(function (body) {
    const xhr = this;
    const url = xhr.__rngU || '';
    const rt = xhr.responseType;
    if (!S.on || !SUBURL.test(url) || (rt && rt !== 'text')) return oSend.apply(this, arguments);
    // le fichier est lu ici, traduit, puis rendu au lecteur comme s'il venait du réseau
    oFetch(url, { credentials: xhr.withCredentials ? 'include' : 'same-origin' })
      .then((r) => r.text().then((t) => ({ r, t })))
      .then(async ({ r, t }) => {
        const out = (await translateFile(t)) || t;
        const def = (k, v) => { try { Object.defineProperty(xhr, k, { configurable: true, get: () => v }); } catch (_) {} };
        def('readyState', 4);
        def('status', r.status);
        def('statusText', r.statusText);
        def('responseText', out);
        def('response', out);
        def('responseURL', r.url);
        const hdr = {};
        r.headers.forEach((v, k) => { hdr[k.toLowerCase()] = v; });
        xhr.getResponseHeader = (k) => (hdr[String(k).toLowerCase()] !== undefined ? hdr[String(k).toLowerCase()] : null);
        xhr.getAllResponseHeaders = () => Object.entries(hdr).map(([k, v]) => k + ': ' + v).join('\r\n');
        for (const type of ['readystatechange', 'progress', 'load', 'loadend']) {
          try { xhr.dispatchEvent(new ProgressEvent(type)); } catch (_) {}
        }
      })
      .catch(() => { try { oSend.call(xhr, body); } catch (_) {} });
  }, oSend);

  /* ---------- 2. pistes de sous-titres des vidéos ---------- */
  const ours = new WeakSet();
  const linked = new WeakMap();
  const tracked = new Set();
  const cueText = (c) => String(c.text || '').replace(/<[^>]+>/g, '').replace(/&amp;/g, '&').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/\s+/g, ' ').trim();
  function copyPos(a, b) {
    for (const k of ['line', 'position', 'size', 'align', 'snapToLines', 'vertical', 'lineAlign', 'positionAlign']) {
      try { if (a[k] !== undefined && a[k] !== 'auto') b[k] = a[k]; } catch (_) {}
    }
  }
  async function syncTrack(t) {
    const L = linked.get(t);
    if (!L || L.busy || !S.on) return;
    const cues = t.cues;
    if (!cues || !cues.length) return;
    const now = L.video.currentTime || 0;
    const list = [];
    for (let i = 0; i < cues.length; i++) if (!L.done.has(cues[i])) list.push(cues[i]);
    if (!list.length) return;
    // les répliques proches du moment regardé d'abord
    list.sort((a, b) => Math.abs(a.startTime - now) - Math.abs(b.startTime - now));
    L.busy = true;
    try {
      for (let k = 0; k < list.length; k += 80) {
        const part = list.slice(k, k + 80);
        const texts = part.map(cueText);
        const r = await bridge('texts', { texts, spoken: true }, 25000);
        if (!r || !r.ok || !r.out) break;
        part.forEach((c, i) => {
          const fr = r.out[i] || texts[i];
          L.done.add(c);
          if (!fr) return;
          FR.add(fr);
          try {
            const nc = new VTTCue(c.startTime, c.endTime, fr);
            copyPos(c, nc);
            L.nt.addCue(nc);
          } catch (_) {}
        });
        note();
      }
    } finally {
      L.busy = false;
    }
  }
  function handleTrack(v, t) {
    if (ours.has(t) || (t.kind !== 'subtitles' && t.kind !== 'captions')) return;
    const L = linked.get(t);
    if (!S.on) {
      if (L && L.nt.mode === 'showing') { L.nt.mode = 'disabled'; t.mode = 'showing'; }
      return;
    }
    if (t.mode === 'showing') {
      if (TLRE.test(t.language || '') || (TL === 'fr' && /fran[cç]ais|french|vf\b/i.test(t.label || ''))) return;
      if (!L) {
        let nt;
        try { nt = v.addTextTrack('subtitles', _t('Français (RustNgo)'), TL); } catch (_) { return; }
        ours.add(nt);
        linked.set(t, { nt, done: new WeakSet(), video: v, busy: false });
        tracked.add(t);
      }
      const M = linked.get(t);
      t.mode = 'hidden'; // ses répliques continuent d'arriver
      M.nt.mode = 'showing';
      syncTrack(t);
    } else if (t.mode === 'disabled' && L && L.nt.mode === 'showing') {
      L.nt.mode = 'disabled';
    }
  }
  function watchVideo(v) {
    if (v.__rngTr) return;
    v.__rngTr = 1;
    const tt = v.textTracks;
    if (!tt) return;
    const check = () => { for (let i = 0; i < tt.length; i++) handleTrack(v, tt[i]); };
    addL.call(tt, 'addtrack', check);
    addL.call(tt, 'change', check);
    addL.call(v, 'loadedmetadata', check);
    check();
  }
  // nouvelles répliques (flux découpés : elles arrivent au fil de la lecture)
  setInterval(() => {
    if (!S.on) return;
    for (const t of tracked) syncTrack(t);
  }, 1500);

  /* ---------- 3. sous-titres écrits dans la page par le lecteur ---------- */
  const CAP = [
    '.ytp-caption-segment', '.jw-text-track-cue', '.vjs-text-track-cue div', '.vjs-text-track-cue', '.plyr__caption',
    '.shaka-text-container span', '.art-subtitle-line', '.art-subtitle', '.dplayer-subtitle', '.fp-captions p', '.mejs-captions-text',
    '.vds-captions [data-part="cue"]', '.media-captions span', '[class*="subtitle" i] span', '[class*="caption-text" i]', '[class*="subtitles" i] p',
  ].join(',');
  // une ligne de sous-titres est posée sur la vidéo : on vérifie qu'elle la recouvre vraiment
  const overVideo = (el) => {
    let p = el;
    let v = null;
    for (let k = 0; k < 7 && p && !v; k++, p = p.parentElement) v = p.querySelector ? p.querySelector('video') : null;
    if (!v) return false;
    const a = el.getBoundingClientRect();
    const b = v.getBoundingClientRect();
    const cx = a.left + a.width / 2, cy = a.top + a.height / 2;
    return a.width > 0 && b.width > 80 && cx >= b.left && cx <= b.right && cy >= b.top && cy <= b.bottom;
  };
  let ytNative = false;
  function capScan() {
    if (!S.on || (ytNative && /youtube\.com$/.test(location.hostname))) return;
    const els = document.querySelectorAll(CAP);
    for (const el of els) {
      if (el.querySelector('div,p,span:not(:empty)') && !el.matches('.ytp-caption-segment')) continue; // le niveau le plus fin
      const text = (el.innerText || el.textContent || '').trim();
      if (!text || el.__rngFr === text || FR.has(text) || !overVideo(el)) continue;
      if (cache.has(text.replace(/\s+/g, ' '))) {
        const fr = cache.get(text.replace(/\s+/g, ' '));
        if (fr) { el.textContent = fr; el.__rngFr = fr; }
        continue;
      }
      el.style.setProperty('visibility', 'hidden');
      const show = setTimeout(() => el.style.removeProperty('visibility'), 1500);
      tr(text).then((fr) => {
        clearTimeout(show);
        el.style.removeProperty('visibility');
        if (fr && (el.innerText || el.textContent || '').trim() === text) { el.textContent = fr; el.__rngFr = fr; note(); }
      });
    }
  }
  // au plus quatre passages par seconde : les pages vidéo bougent sans arrêt (chat, commentaires)
  let capPending = false, capLast = 0;
  const capObs = new MutationObserver(() => {
    if (!S.on || capPending) return;
    capPending = true;
    const wait = Math.max(0, 250 - (Date.now() - capLast));
    setTimeout(() => requestAnimationFrame(() => { capPending = false; capLast = Date.now(); capScan(); }), wait);
  });

  /* ---------- YouTube : traduction automatique du lecteur ---------- */
  function youtube() {
    if (!IS_TOP || !/(^|\.)youtube\.com$/.test(location.hostname)) return;
    setInterval(() => {
      if (!S.on) return;
      const p = document.getElementById('movie_player');
      if (!p || typeof p.getOption !== 'function') return;
      try {
        const cur = p.getOption('captions', 'track');
        if (!cur || !cur.languageCode) return;
        const tl = cur.translationLanguage && cur.translationLanguage.languageCode;
        if (TLRE.test(cur.languageCode) || TLRE.test(tl || '')) { ytNative = true; return; }
        p.setOption('captions', 'track', Object.assign({}, cur, { translationLanguage: { languageCode: TL, languageName: _t('Français (langue cible)') } }));
        ytNative = true;
        note();
      } catch (_) {}
    }, 2000);
  }

  /* ---------- démarrage : vidéos de ce cadre ---------- */
  let started = false;
  function start() {
    if (started) return;
    started = true;
    const vids = document.getElementsByTagName('video');
    const scan = () => {
      if (!S.on) return;
      for (let i = 0; i < vids.length; i++) watchVideo(vids[i]);
      if (vids.length && !capObs.__on) {
        capObs.__on = true;
        capObs.observe(document.documentElement, { childList: true, subtree: true, characterData: true });
        capScan();
      }
    };
    setInterval(scan, 2000);
    scan();
    youtube();
  }
  if (document.readyState === 'loading') addL.call(document, 'DOMContentLoaded', start, { once: true });
  else start();

  /* ---------- signe discret (page principale) ---------- */
  let noted = false;
  function note() {
    if (noted) return;
    noted = true;
    if (!IS_TOP) { try { window.top.postMessage({ rngtr: N, cmd: 'noted' }, '*'); } catch (_) {} return; }
    showNote();
  }
  function showNote() {
    try {
      const d = document.createElement('div');
      d.textContent = _t('Sous-titres traduits en français par RustNgo');
      d.style.cssText = 'position:fixed!important;left:50%!important;top:14px!important;transform:translateX(-50%)!important;z-index:2147483646!important;font:600 13px "Segoe UI",system-ui,sans-serif!important;color:#fff!important;background:rgba(30,34,87,.92)!important;padding:7px 14px!important;border-radius:10px!important;pointer-events:none!important;transition:opacity .4s!important;';
      (document.body || document.documentElement).appendChild(d);
      setTimeout(() => { d.style.opacity = '0'; setTimeout(() => d.remove(), 500); }, 3500);
    } catch (_) {}
  }
  if (IS_TOP) {
    addL.call(window, 'message', (e) => {
      const d = e.data;
      if (d && d.rngtr === N && d.cmd === 'noted' && !noted) { noted = true; showNote(); }
    });
  }

  /* ---------- marche / arrêt (réglage ou barre 文A) ---------- */
  function setSubs(on) {
    S.on = !!on;
    for (const t of tracked) { const v = linked.get(t); if (v) handleTrack(v.video, t); }
    try { for (let i = 0; i < window.frames.length; i++) window.frames[i].postMessage({ rngtr: N, cmd: 'subs', on: S.on }, '*'); } catch (_) {}
  }
  // langue d'arrivée changée : les répliques déjà traduites sont oubliées et retraduites
  function relang() {
    cache.clear();
    FR.clear();
    setSubs(S.on);
    try { for (let i = 0; i < window.frames.length; i++) window.frames[i].postMessage({ rngtr: N, cmd: 'relang' }, '*'); } catch (_) {}
  }
  Object.defineProperty(window, '__rngTr', { value: Object.freeze({ setSubs, relang }), configurable: false, enumerable: false });
})();
