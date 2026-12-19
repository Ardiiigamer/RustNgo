// RustNgo : aides dans la page principale (pas dans ses cadres).
// - Gestes de souris : clic droit maintenu et glisser (← retour, → avancer, ↓ nouvel onglet,
//   ↓→ fermer l'onglet, ↑↓ actualiser, ↑ haut de la page, ↓↑ bas de la page).
// - Texte de la page pour la recherche dans l'historique (jamais en navigation privée, jamais
//   sur les pages de connexion ni les sites sensibles : c'est RustNgo qui décide d'en demander).
// Les messages vers RustNgo portent un jeton de session.
(() => {
  'use strict';
  if (window.top !== window || window.__rngPage) return;
  const N = '__PAGENONCE__';
  let CFG = __PAGECFG__;
  // textes dans la langue de l'interface (dictionnaire joint par RustNgo)
  const __D = typeof __I18N__ === 'object' ? __I18N__ : {};
  const _t = (s, ...a) => { let i = 0; return (__D[s] || s).replace(/\{(\d?)\}/g, (m, n) => { const v = n === '' ? a[i++] : a[+n]; return v == null ? '' : v; }); };
  const wv = window.chrome && window.chrome.webview;
  if (!wv) return;
  const post = (op, o) => {
    try { wv.postMessage(JSON.stringify(Object.assign({ rng: 'page', n: N, op }, o || {}))); } catch (e) {}
  };
  // défini tout de suite : RustNgo trouve toujours ses fonctions, même si une partie échoue sur un site
  const API = {};
  window.__rngPage = API;
  // le script démarre avant que la page n'existe : on attend sa racine pour y poser des styles
  const whenRoot = (f) => {
    const run = () => { try { f(); } catch (e) {} };
    if (document.documentElement) return run();
    const mo = new MutationObserver(() => { if (document.documentElement) { mo.disconnect(); run(); } });
    mo.observe(document, { childList: true });
  };

  /* ---------- gestes de souris ---------- */
  const NAMES = { L: _t('← Retour'), R: _t('→ Avancer'), D: _t('↓ Nouvel onglet'), DR: _t('↓→ Fermer l’onglet'), UD: _t('↑↓ Actualiser'), U: _t('↑ Haut de la page'), DU: _t('↓↑ Bas de la page') };
  let G = null, eat = false, hint = null;
  const showHint = (path) => {
    if (!hint) {
      const host = document.createElement('div');
      host.style.cssText = 'all:initial;position:fixed;left:50%;top:42%;transform:translate(-50%,-50%);z-index:2147483647;pointer-events:none';
      const sh = host.attachShadow({ mode: 'closed' });
      const b = document.createElement('div');
      b.style.cssText = 'font:600 15px "Segoe UI",system-ui,sans-serif;color:#fff;background:rgba(20,22,28,.82);padding:10px 16px;border-radius:12px;box-shadow:0 4px 18px rgba(0,0,0,.3)';
      sh.appendChild(b);
      hint = { host, b };
    }
    hint.b.textContent = NAMES[path] || path.replace(/L/g, '←').replace(/R/g, '→').replace(/U/g, '↑').replace(/D/g, '↓') + ' (aucune action)';
    if (!hint.host.isConnected) (document.body || document.documentElement).appendChild(hint.host);
  };
  const hideHint = () => { if (hint && hint.host.isConnected) hint.host.remove(); };
  addEventListener('mousedown', (e) => {
    if (e.button !== 2 || !CFG.gestures) return;
    G = { lx: e.clientX, ly: e.clientY, path: '' };
  }, true);
  addEventListener('mousemove', (e) => {
    if (!G) return;
    if (!(e.buttons & 2)) { G = null; hideHint(); return; }
    const dx = e.clientX - G.lx, dy = e.clientY - G.ly;
    if (Math.abs(dx) < 28 && Math.abs(dy) < 28) return;
    const d = Math.abs(dx) > Math.abs(dy) ? (dx > 0 ? 'R' : 'L') : (dy > 0 ? 'D' : 'U');
    if (G.path.slice(-1) !== d && G.path.length < 4) G.path += d;
    G.lx = e.clientX; G.ly = e.clientY;
    showHint(G.path);
  }, true);
  addEventListener('mouseup', (e) => {
    if (e.button !== 2 || !G) return;
    const path = G.path;
    G = null;
    hideHint();
    if (!path) return;
    // le menu du clic droit ne s'ouvre pas après un geste
    eat = true;
    setTimeout(() => { eat = false; }, 500);
    if (path === 'U') scrollTo({ top: 0, behavior: 'smooth' });
    else if (path === 'DU') scrollTo({ top: document.documentElement.scrollHeight, behavior: 'smooth' });
    else if (NAMES[path]) post('gesture', { g: path });
  }, true);
  addEventListener('contextmenu', (e) => {
    if (eat || (G && G.path)) { e.preventDefault(); e.stopImmediatePropagation(); eat = false; }
  }, true);
  addEventListener('blur', () => { G = null; hideHint(); });

  /* ---------- sélection et copie débloquées (sites qui les empêchent, au choix de l'utilisateur) ---------- */
  // Le texte redevient sélectionnable, et les blocages du site (sélection, copie, clic droit, Ctrl+C / Ctrl+A)
  // sont arrêtés avant d'atteindre ses scripts. Seulement sur les sites choisis : ailleurs, rien ne change.
  let copyEl = null;
  const copyOn = () => !!copyEl;
  const stopCopyBlock = (e) => { if (copyOn()) e.stopImmediatePropagation(); };
  for (const t of ['selectstart', 'copy', 'cut', 'contextmenu']) addEventListener(t, stopCopyBlock, true);
  addEventListener('keydown', (e) => {
    if (copyOn() && (e.ctrlKey || e.metaKey) && !e.altKey && ['c', 'a', 'x'].includes((e.key || '').toLowerCase())) e.stopImmediatePropagation();
  }, true);
  const copyApply = () => {
    const want = location.protocol.startsWith('http') && onList(CFG.copy);
    if (want && !copyEl) {
      copyEl = document.createElement('style');
      copyEl.id = 'rng-copy';
      copyEl.textContent = '*,*::before,*::after{-webkit-user-select:text!important;user-select:text!important}';
      whenRoot(() => { if (copyEl) (document.head || document.documentElement).appendChild(copyEl); });
    } else if (!want && copyEl) { copyEl.remove(); copyEl = null; }
  };

  /* ---------- mode sombre des sites qui n'en ont pas ---------- */
  // Sous Windows, c'est le mode sombre de Chromium (réglé par RustNgo pour l'onglet, images intactes).
  // Ailleurs : couleurs inversées, puis images et vidéos remises à l'endroit ; rien si la page est déjà sombre.
  const host = location.hostname.replace(/^www\./, '').toLowerCase();
  const onList = (l) => (l || []).some((p) => host === p || host.endsWith('.' + p));
  // Les médias sont remis à l'endroit une seule fois : pas ceux qui sont dans un élément déjà remis
  // (sinon une image dans un fond d'image ressort inversée). « contrast(1.087) » compense le « .92 » de la page.
  const MEDIA = 'img,video,canvas,iframe,embed,object,svg image,[style*="background-image"],[data-rng-pip],[data-rng-bg]';
  const DARK_CSS = `html{filter:invert(1) hue-rotate(180deg) contrast(.92)!important;background:#fff!important}
:is(${MEDIA}):not(:is(${MEDIA.replace('svg image,', '')}) *){filter:contrast(1.087) invert(1) hue-rotate(180deg)!important}`;
  let darkEl = null;
  // images de fond posées par une feuille de style (pas seulement dans l'attribut « style ») : bannières,
  // couvertures, avatars. Les grands blocs pleins de texte (fond décoratif de la page) restent assombris.
  let bgObs = null;
  const markBg = (root) => {
    if (!darkEl || !root || root.nodeType !== 1) return;
    const list = [root, ...root.querySelectorAll('*')];
    for (let i = 0; i < list.length && i < 6000; i++) {
      const el = list[i];
      if (el === document.body || el === document.documentElement || el.hasAttribute('data-rng-bg')) continue;
      const bg = getComputedStyle(el).backgroundImage;
      if (bg && bg.includes('url(') && (el.textContent || '').length < 300) el.setAttribute('data-rng-bg', '');
    }
  };
  const watchBg = () => {
    if (bgObs || !document.body) return;
    markBg(document.body);
    let todo = [];
    let t = 0;
    bgObs = new MutationObserver((ms) => {
      for (const m of ms) for (const n of m.addedNodes) if (n.nodeType === 1) todo.push(n);
      if (!t) t = setTimeout(() => { t = 0; const l = todo; todo = []; if (l.length > 400) markBg(document.body); else l.forEach(markBg); }, 400);
    });
    bgObs.observe(document.body, { childList: true, subtree: true });
  };
  const lum = (c) => {
    const m = /rgba?\((\d+),\s*(\d+),\s*(\d+)(?:,\s*([\d.]+))?/.exec(c || '');
    if (!m || (m[4] !== undefined && +m[4] < 0.5)) return null;
    return (0.2126 * m[1] + 0.7152 * m[2] + 0.0722 * m[3]) / 255;
  };
  const alreadyDark = () => {
    for (const el of [document.body, document.documentElement]) {
      if (!el) continue;
      const l = lum(getComputedStyle(el).backgroundColor);
      if (l !== null) return l < 0.4;
    }
    return false;
  };
  const darkWanted = () => {
    const d = CFG.dark || {};
    if (d.native) return false;
    if (onList(d.off)) return false;
    if (onList(d.on)) return 'force';
    if (d.mode === 'on') return true;
    if (d.mode === 'auto') return matchMedia('(prefers-color-scheme: dark)').matches;
    return false;
  };
  const darkApply = () => {
    const w = darkWanted();
    if (w && !darkEl) {
      darkEl = document.createElement('style');
      darkEl.id = 'rng-dark';
      darkEl.textContent = DARK_CSS;
      (document.head || document.documentElement).appendChild(darkEl);
      // déjà sombre : on retire l'inversion une fois les styles de la page connus
      const check = () => {
        if (darkEl && w !== 'force' && alreadyDark()) { darkEl.remove(); darkEl = null; }
        if (darkEl) watchBg();
      };
      if (document.readyState === 'loading') addEventListener('DOMContentLoaded', check); else check();
    } else if (!w && darkEl) {
      darkEl.remove(); darkEl = null;
      if (bgObs) { bgObs.disconnect(); bgObs = null; }
    }
  };
  if (location.protocol.startsWith('http')) whenRoot(darkApply);
  copyApply();

  /* ---------- texte de la page (recherche dans l'historique) ---------- */
  // RustNgo le demande une fois la page chargée ; une page avec un mot de passe ne le donne jamais.
  const pageText = () => {
    if (document.querySelector('input[type=password]')) return '';
    const b = document.body;
    if (!b) return '';
    const t = (b.innerText || '').replace(/\s+/g, ' ').trim();
    return t.slice(0, 20000);
  };

  /* ---------- chapitre de scans : série, numéro, liens ---------- */
  // même clé de série que la traduction des scans
  const seriesKey = () => {
    let p = location.pathname.replace(/\/+$/, '');
    const seg = p.split('/').filter(Boolean);
    if (seg.length >= 3 && /^(read|reader|lecture|viewer|chapters?|chapitre)$/i.test(seg[0])) return (location.host + '/' + seg[0] + '/' + seg[1]).slice(0, 200);
    p = p.replace(/\/(?:chapter|chapitre|chap|ch|episode|ep|e|capitulo|vol)[-_]?\d+[^/]*$/i, '')
      .replace(/[-_](?:chapter|chapitre|chap|ch|episode|ep)[-_]?\d+.*$/i, '')
      .replace(/\/\d+(?:[-_.]\d+)?$/, '');
    return (location.host + p).slice(0, 200);
  };
  const NUM_RE = /(?:\bchap(?:ter|itre)?\b\.?|\bch\.?|\bepisode\b|épisode|\bép\.?|\bep\b\.?)\s*[-:]?\s*(\d+(?:[.,]\d+)?)/i;
  const URL_RE = /(?:chapter|chapitre|chap|ch|episode|ep|capitulo)[-_/.]?(\d+)(?:[-_.](\d{1,2})\b)?/i;
  const norm = (t) => (t || '').toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g, '').replace(/[^a-z0-9]+/g, ' ').trim();
  // grandes images empilées en colonne : les pages d'un chapitre
  const pageImages = () => {
    const big = [...document.images].filter((im) => {
      const r = im.getBoundingClientRect();
      if (r.width < 260) return false;
      const ratio = (im.naturalHeight || r.height) / (im.naturalWidth || r.width);
      return ratio > 0.55 && (im.naturalHeight || r.height) >= 300;
    });
    if (big.length < 2) return big;
    const lefts = big.map((im) => im.getBoundingClientRect().left).sort((a, b) => a - b);
    const mid = lefts[lefts.length >> 1];
    return big.filter((im) => Math.abs(im.getBoundingClientRect().left - mid) < 60);
  };
  const chapterLike = () => URL_RE.test(location.pathname) || NUM_RE.test(document.title) || /\/(read|reader|lecture|viewer)\//i.test(location.pathname);
  const findLink = (dir) => {
    const rel = document.querySelector(`link[rel="${dir}"][href], a[rel="${dir}"][href]`);
    if (rel && rel.href && rel.href.startsWith('http')) return rel.href;
    const words = dir === 'next' ? /^(next|suivant|chapitre suivant|next chapter|›|»|→|>)/i : /^(prev|précédent|previous|chapitre précédent|prev chapter|previous chapter|‹|«|←|<)/i;
    const cls = dir === 'next' ? /(^|[-_ ])next|suivant/ : /(^|[-_ ])prev|precedent/;
    for (const a of document.querySelectorAll('a[href]')) {
      if (!a.href.startsWith(location.origin) || a.href.split('#')[0] === location.href.split('#')[0]) continue;
      const t = (a.innerText || a.getAttribute('aria-label') || a.title || '').trim();
      const c = ((typeof a.className === 'string' ? a.className : '') + ' ' + (a.id || '')).toLowerCase();
      if (words.test(t) || (!t && cls.test(c)) || (t.length < 3 && cls.test(c))) return a.href;
    }
    return '';
  };
  const chapterInfo = () => {
    const imgs = pageImages();
    if (!(imgs.length >= 3 && chapterLike()) && imgs.length < 8) return null;
    const title = document.title || '';
    const h = document.querySelector('h1, h2');
    let num = NaN;
    for (const t of [title, h ? h.innerText : '']) { const m = NUM_RE.exec(t || ''); if (m) { num = parseFloat(m[1].replace(',', '.')); break; } }
    if (isNaN(num)) { const m = URL_RE.exec(location.pathname); if (m) num = parseFloat(m[1] + (m[2] ? '.' + m[2] : '')); }
    // nom de la série : ce qui précède « Chapitre N » dans le titre, sans le nom du site
    let name = '';
    const m = /^(.*?)[\s\-–—:|,]*(?:\bchap(?:ter|itre)?\b|\bch\.|\bepisode\b|épisode|\bep\.)/i.exec(title);
    if (m && m[1].trim()) name = m[1].trim();
    if (!name) { const og = document.querySelector('meta[property="og:title"]'); name = (og && og.content) || (h && h.innerText) || title; }
    name = name.replace(/\s*[|–—-]\s*[^|–—-]{2,40}$/, (x) => (name.length - x.length >= 3 ? '' : x)).replace(/^(read|lire)\s+/i, '').trim().slice(0, 120);
    // page de la série
    let seriesUrl = '';
    const seg = location.pathname.split('/').filter(Boolean);
    const links = [...document.querySelectorAll('a[href]')].filter((a) => a.href.startsWith(location.origin));
    if (seg.length >= 3 && /^(read|reader|lecture|viewer|chapters?|chapitre)$/i.test(seg[0])) {
      const c = links.map((a) => a.href).filter((u) => { try { const p = new URL(u).pathname; return p.includes('/' + seg[1]) && !p.startsWith('/' + seg[0] + '/'); } catch (e) { return false; } }).sort((a, b) => a.length - b.length);
      if (c.length) seriesUrl = c[0];
    }
    if (!seriesUrl && norm(name).length >= 3) { const a = links.find((a) => norm(a.innerText) === norm(name)); if (a) seriesUrl = a.href; }
    if (!seriesUrl) {
      const p = location.pathname.replace(/\/+$/, '').replace(/\/(?:chapter|chapitre|chap|ch|episode|ep)\/\d+.*$/i, '')
        .replace(/\/(?:chapter|chapitre|chap|ch|episode|ep|e|capitulo|vol)[-_]?\d+[^/]*$/i, '')
        .replace(/[-_](?:chapter|chapitre|chap|ch|episode|ep)[-_]?\d+.*$/i, '').replace(/\/\d+(?:[-_.]\d+)?$/, '');
      seriesUrl = location.origin + (p || '/');
    }
    const og = document.querySelector('meta[property="og:image"]');
    return { series: seriesKey(), name, num: isNaN(num) ? 0 : num, url: location.href, seriesUrl, cover: (og && og.content && og.content.startsWith('http')) ? og.content : '', next: findLink('next'), prev: findLink('prev') };
  };
  // détection (les pages arrivent souvent après le chargement) ; un site d'une seule page change d'adresse sans recharger
  let chapKey = '', chap = null, tries = 0;
  const pageKey = () => location.origin + location.pathname + location.search;
  const detect = () => {
    if (pageKey() !== chapKey) { chapKey = pageKey(); chap = null; tries = 0; progF = -1; }
    if (chap || tries > 25) return;
    tries++;
    const c = chapterInfo();
    if (c) { chap = c; post('chapter', c); if (READER) READER.refresh(); }
  };
  // où en est la lecture du chapitre (toutes les 5 s au plus, et seulement si ça a bougé)
  let progAt = 0, progF = -1;
  const progress = () => {
    if (!chap || Date.now() - progAt < 5000) return;
    const se = document.scrollingElement || document.documentElement;
    const hh = se.scrollHeight - innerHeight;
    if (hh < innerHeight * 2) return;
    const f = Math.max(0, Math.min(1, se.scrollTop / hh));
    if (Math.abs(f - progF) < 0.01) return;
    progAt = Date.now();
    progF = f;
    post('progress', { series: chap.series, url: location.href, title: document.title, frac: f });
  };
  setInterval(() => { detect(); progress(); }, 1500);

  /* ---------- article à lire ? (bouton « mode lecture » dans la barre d'adresse) ---------- */
  // même idée que isProbablyReaderable de Mozilla : assez de longs paragraphes
  let artKey = '';
  const articleCheck = () => {
    if (chap || pageKey() === artKey) return;
    artKey = pageKey();
    let score = 0;
    for (const n of document.querySelectorAll('p, pre, article')) {
      if (n.matches('li p')) continue;
      const len = (n.textContent || '').trim().length;
      if (len < 140) continue;
      score += Math.sqrt(len - 140);
      if (score > 20) break;
    }
    if (score > 20) post('article', { ok: true });
  };
  addEventListener('load', () => setTimeout(articleCheck, 1200));
  setInterval(() => { if (pageKey() !== artKey && document.readyState === 'complete') articleCheck(); }, 3000);
  if (document.readyState !== 'loading') setTimeout(detect, 300); else addEventListener('DOMContentLoaded', () => setTimeout(detect, 300));

  /* ---------- mode lecture des scans : seulement les pages, en grand, sur fond sombre ---------- */
  let READER = null;
  const KEEP = (el) => el.id === 'rngs-ui' || el.id === 'rngs-style' || el.id === 'rng-reader-ui' || (el.classList && el.classList.contains('rngs-layer'));
  const hide = (el, list) => { if (KEEP(el) || el.tagName === 'SCRIPT' || el.tagName === 'STYLE' || el.tagName === 'LINK') return; list.push([el, el.style.getPropertyValue('display'), el.style.getPropertyPriority('display')]); el.style.setProperty('display', 'none', 'important'); };
  const readerOn = () => {
    const imgs = pageImages();
    if (imgs.length < 1) return false;
    let C = imgs[0].parentElement;
    while (C && !imgs.every((im) => C.contains(im))) C = C.parentElement;
    if (!C || C === document.documentElement) return false;
    const hidden = [];
    for (let n = C; n && n.parentElement && n !== document.body; n = n.parentElement) for (const sib of n.parentElement.children) if (sib !== n) hide(sib, hidden);
    // les conteneurs de la colonne prennent toute la largeur : la colonne peut se centrer
    const path = [];
    for (let n = C.parentElement; n && n !== document.body && n !== document.documentElement; n = n.parentElement) { n.setAttribute('data-rng-path', ''); path.push(n); }
    for (const ch of [...C.children]) if (!imgs.some((im) => ch.contains(im) || ch === im)) hide(ch, hidden);
    const css = document.createElement('style');
    css.id = 'rng-reader-css';
    css.textContent = `html,body{background:#0e0f12!important;margin:0!important;padding:0!important;overflow-x:hidden!important}
      [data-rng-col]{max-width:min(100vw,${CFG.readerWidth || 860}px)!important;margin:0 auto!important;padding:0!important;background:#0e0f12!important;float:none!important;position:static!important;width:auto!important;transform:none!important}
      [data-rng-path]{display:block!important;width:auto!important;max-width:none!important;margin:0!important;padding:0!important;float:none!important;position:static!important;transform:none!important;background:#0e0f12!important;border:0!important;box-shadow:none!important}
      [data-rng-col] img{display:block!important;width:100%!important;height:auto!important;max-width:100%!important;margin:0 auto!important;padding:0!important;border:0!important}`;
    document.head.appendChild(css);
    C.setAttribute('data-rng-col', '');
    // barre discrète en bas : chapitre précédent, suivant, quitter
    const host = document.createElement('div');
    host.id = 'rng-reader-ui';
    host.style.cssText = 'all:initial;position:fixed;left:50%;bottom:18px;transform:translateX(-50%);z-index:2147483647;transition:opacity .25s;opacity:1';
    const sh = host.attachShadow({ mode: 'closed' });
    sh.innerHTML = `<style>.b{display:flex;gap:6px;align-items:center;font:13px "Segoe UI",system-ui,sans-serif;background:rgba(24,26,32,.92);color:#eee;border:1px solid #333842;border-radius:12px;padding:6px;box-shadow:0 8px 24px rgba(0,0,0,.4)}
      button{font:inherit;color:#eee;background:transparent;border:0;border-radius:8px;padding:7px 12px;cursor:pointer}button:hover:not(:disabled){background:#2c3039}button:disabled{opacity:.35;cursor:default}
      .n{padding:0 8px;color:#aab;white-space:nowrap}</style>
      <div class="b"><button id="p">${_t('‹ Précédent')}</button><span class="n" id="t"></span><button id="x" title="${_t('Échap')}">${_t('Quitter')}</button><button id="n">${_t('Suivant ›')}</button></div>`;
    const $s = (id) => sh.getElementById(id);
    $s('p').onclick = () => go('prev');
    $s('n').onclick = () => go('next');
    $s('x').onclick = () => post('reader', { on: false });
    document.documentElement.appendChild(host);
    let idle = 0;
    const wake = () => { host.style.opacity = '1'; clearTimeout(idle); idle = setTimeout(() => { host.style.opacity = '0'; }, 2500); };
    addEventListener('mousemove', wake, true);
    wake();
    const refresh = () => {
      const c = chap || {};
      $s('t').textContent = c.num ? _t('Chapitre {}', c.num) : '';
      $s('p').disabled = !c.prev;
      $s('n').disabled = !c.next;
    };
    READER = { hidden, css, host, C, path, wake, refresh };
    refresh();
    return true;
  };
  const go = (dir) => {
    const c = chap || {};
    const u = dir === 'next' ? c.next : c.prev;
    if (u) location.href = u;
  };
  const readerOff = () => {
    if (!READER) return;
    for (const [el, v, prio] of READER.hidden) { if (v) el.style.setProperty('display', v, prio); else el.style.removeProperty('display'); }
    READER.css.remove();
    READER.host.remove();
    READER.C.removeAttribute('data-rng-col');
    for (const n of READER.path) n.removeAttribute('data-rng-path');
    removeEventListener('mousemove', READER.wake, true);
    READER = null;
  };
  addEventListener('keydown', (e) => {
    if (!READER || e.ctrlKey || e.altKey || e.metaKey) return;
    const t = e.target;
    if (t && (t.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName))) return;
    if (e.key === 'ArrowRight') { e.preventDefault(); go('next'); }
    else if (e.key === 'ArrowLeft') { e.preventDefault(); go('prev'); }
  }, true);

  /* ---------- YouTube : passer les passages sponsorisés (SponsorBlock) ---------- */
  const onYT = /(^|\.)youtube\.com$/.test(location.hostname);
  let SB = { id: '', segs: [], done: new Set() };
  const ytId = () => {
    try {
      const u = new URL(location.href);
      if (u.pathname === '/watch') return u.searchParams.get('v') || '';
      const m = /^\/shorts\/([\w-]{11})/.exec(u.pathname);
      return m ? m[1] : '';
    } catch (e) { return ''; }
  };
  const SB_NAMES = { sponsor: _t('Passage sponsorisé passé'), selfpromo: _t('Autopromotion passée'), interaction: _t('Rappel « abonne-toi » passé') };
  let sbToast = null;
  const toast = (text, undo) => {
    if (sbToast) sbToast.remove();
    const host = document.createElement('div');
    host.style.cssText = 'all:initial;position:fixed;left:24px;bottom:90px;z-index:2147483647';
    const sh = host.attachShadow({ mode: 'closed' });
    // construit sans innerHTML : YouTube l'interdit (Trusted Types)
    const box = document.createElement('div');
    box.style.cssText = 'display:flex;gap:10px;align-items:center;font:600 13px "Segoe UI",system-ui,sans-serif;color:#fff;background:rgba(20,22,28,.92);padding:8px 8px 8px 14px;border-radius:10px;box-shadow:0 6px 20px rgba(0,0,0,.35)';
    const span = document.createElement('span');
    span.textContent = text;
    const btn = document.createElement('button');
    btn.textContent = _t('Revenir');
    btn.style.cssText = 'font:inherit;color:#fff;background:#2563eb;border:0;border-radius:7px;padding:6px 10px;cursor:pointer';
    btn.onclick = () => { undo(); host.remove(); };
    box.append(span, btn);
    sh.appendChild(box);
    document.documentElement.appendChild(host);
    sbToast = host;
    setTimeout(() => host.remove(), 5000);
  };
  const sbTick = () => {
    if (!CFG.sb) return;
    const id = ytId();
    if (id && id !== SB.id) { SB = { id, segs: [], done: new Set() }; post('sb', { id }); }
    if (!SB.segs.length) return;
    const v = document.querySelector('video.html5-main-video') || document.querySelector('video');
    if (!v || !isFinite(v.duration)) return;
    for (const s of SB.segs) {
      if (SB.done.has(s.start)) continue;
      if (v.currentTime >= s.start && v.currentTime < s.end - 0.4) {
        SB.done.add(s.start);
        const from = v.currentTime;
        v.currentTime = Math.min(s.end, v.duration - 0.1);
        toast(SB_NAMES[s.category] || _t('Passage passé'), () => { v.currentTime = from; });
        break;
      }
    }
  };
  if (onYT) setInterval(sbTick, 400);

  /* ---------- YouTube : mur « Les bloqueurs de publicité ne respectent pas… » ---------- */
  // Si YouTube coupe quand même la lecture, on ne laisse pas l'utilisateur coincé : réessayer avec
  // des listes fraîches (leurs correctifs changent souvent), ou autoriser les pubs sur YouTube.
  let wallSeen = '';
  const wallTick = () => {
    if (!CFG.ytwall) return;
    const id = ytId();
    if (!id || id === wallSeen) return;
    const link = document.querySelector('#error-screen a[href*="answer/3037019"], yt-playability-error-supported-renderers a[href*="answer/3037019"], .ytp-error a[href*="answer/3037019"]');
    if (!link) return;
    wallSeen = id;
    // le même lien sert aussi au contrôle « confirmez que vous n'êtes pas un robot » :
    // RustNgo lit le message et n'affiche l'avis que pour un vrai mur anti-bloqueur
    const box = link.closest('#error-screen, yt-playability-error-supported-renderers, .ytp-error') || link.parentElement;
    post('ytwall', { id, text: ((box && box.innerText) || '').slice(0, 600) });
  };
  API.ytNotice = (id) => {
    if (document.getElementById('rng-ytwall')) return;
    const host = document.createElement('div');
    host.id = 'rng-ytwall';
    host.style.cssText = 'all:initial;position:fixed;left:50%;top:84px;transform:translateX(-50%);z-index:2147483647';
    const sh = host.attachShadow({ mode: 'closed' });
    const box = document.createElement('div');
    box.style.cssText = 'display:grid;grid-template-columns:1fr auto;gap:10px 8px;align-items:start;width:min(560px,90vw);font:500 13.5px "Segoe UI",system-ui,sans-serif;color:#fff;background:rgba(20,22,28,.95);padding:12px 10px 12px 16px;border-radius:12px;box-shadow:0 8px 28px rgba(0,0,0,.4)';
    const text = document.createElement('span');
    text.style.cssText = 'line-height:1.4;padding-top:3px';
    text.textContent = _t('YouTube a repéré le bloqueur de RustNgo et coupe la lecture.');
    const mk = (label, primary, op) => {
      const b = document.createElement('button');
      b.textContent = label;
      b.style.cssText = `font:600 13px "Segoe UI",system-ui,sans-serif;color:#fff;background:${primary ? '#2563eb' : 'rgba(255,255,255,.14)'};border:0;border-radius:8px;padding:7px 12px;cursor:pointer`;
      b.onclick = () => { post(op, { id }); host.remove(); };
      return b;
    };
    const close = document.createElement('button');
    close.textContent = '×';
    close.title = _t('Fermer');
    close.style.cssText = 'font:600 16px system-ui;color:#fff;background:none;border:0;cursor:pointer;padding:2px 6px';
    close.onclick = () => host.remove();
    const row = document.createElement('div');
    row.style.cssText = 'grid-column:1 / -1;display:flex;flex-wrap:wrap;gap:8px';
    row.append(mk(_t('Réessayer avec des listes à jour'), true, 'ytretry'), mk(_t('Autoriser les pubs sur YouTube'), false, 'ytallow'));
    box.append(text, close, row);
    sh.appendChild(box);
    document.documentElement.appendChild(host);
  };
  if (onYT) setInterval(wallTick, 1000);

  /* ---------- capture d'une zone : on la trace à la souris ---------- */
  const zone = () => {
    if (document.getElementById('rng-zone')) return;
    const ov = document.createElement('div');
    ov.id = 'rng-zone';
    ov.style.cssText = 'all:initial;position:fixed;inset:0;z-index:2147483647;cursor:crosshair;background:rgba(0,0,0,.28)';
    const box = document.createElement('div');
    box.style.cssText = 'position:fixed;border:2px solid #2563eb;background:transparent;display:none;box-shadow:0 0 0 9999px rgba(0,0,0,.35);pointer-events:none';
    const tip = document.createElement('div');
    tip.textContent = _t('Trace la zone à capturer avec la souris · Échap pour annuler');
    tip.style.cssText = 'position:fixed;left:50%;top:16px;transform:translateX(-50%);font:600 13px "Segoe UI",system-ui,sans-serif;color:#fff;background:rgba(20,22,28,.9);padding:8px 14px;border-radius:10px;pointer-events:none';
    ov.append(box, tip);
    document.documentElement.appendChild(ov);
    let x0 = null, y0 = null, r = null;
    const end = (ok) => {
      ov.remove();
      removeEventListener('keydown', esc, true);
      if (!ok || !r || r.w < 8 || r.h < 8) return;
      // une image après le retrait du calque : RustNgo capture la zone telle que la page l'affiche
      requestAnimationFrame(() => requestAnimationFrame(() => post('zone', { x: r.x + scrollX, y: r.y + scrollY, w: r.w, h: r.h, dpr: devicePixelRatio || 1 })));
    };
    const esc = (e) => { if (e.key === 'Escape') { e.preventDefault(); end(false); } };
    addEventListener('keydown', esc, true);
    ov.addEventListener('mousedown', (e) => { if (e.button !== 0) return; x0 = e.clientX; y0 = e.clientY; box.style.display = 'block'; tip.style.display = 'none'; e.preventDefault(); });
    ov.addEventListener('mousemove', (e) => {
      if (x0 === null) return;
      r = { x: Math.min(x0, e.clientX), y: Math.min(y0, e.clientY), w: Math.abs(e.clientX - x0), h: Math.abs(e.clientY - y0) };
      Object.assign(box.style, { left: r.x + 'px', top: r.y + 'px', width: r.w + 'px', height: r.h + 'px' });
    });
    ov.addEventListener('mouseup', () => end(true));
  };

  /* ---------- vidéo flottante : la vidéo (ou son lecteur intégré) remplit la petite fenêtre ---------- */
  let PIP = null;
  const area = (el) => { const r = el.getBoundingClientRect(); return r.width * r.height; };
  const pipOn = () => {
    let el = [...document.querySelectorAll('video')].filter((v) => area(v) > 120 * 80).sort((a, b) => area(b) - area(a))[0];
    const isVideo = !!el;
    if (!el) el = [...document.querySelectorAll('iframe')].filter((f) => area(f) > 200 * 120).sort((a, b) => area(b) - area(a))[0];
    if (!el) return false;
    el.setAttribute('data-rng-pip', '');
    const path = [];
    for (let n = el.parentElement; n && n !== document.documentElement; n = n.parentElement) { n.setAttribute('data-rng-pip-path', ''); path.push(n); }
    const css = document.createElement('style');
    css.textContent = `[data-rng-pip]{position:fixed!important;inset:0!important;width:100vw!important;height:100vh!important;max-width:none!important;max-height:none!important;min-width:0!important;min-height:0!important;margin:0!important;padding:0!important;z-index:2147483647!important;background:#000!important;object-fit:contain!important;transform:none!important;border:0!important;border-radius:0!important;visibility:visible!important;opacity:1!important}
[data-rng-pip-path]{transform:none!important;filter:none!important;contain:none!important;will-change:auto!important;perspective:none!important;clip-path:none!important;backdrop-filter:none!important}
html,body{overflow:hidden!important}`;
    document.documentElement.appendChild(css);
    const hadControls = isVideo ? el.controls : false;
    if (isVideo) el.controls = true;
    PIP = { el, css, path, hadControls, isVideo };
    return true;
  };
  const pipOff = () => {
    if (!PIP) return;
    PIP.el.removeAttribute('data-rng-pip');
    for (const n of PIP.path) n.removeAttribute('data-rng-pip-path');
    PIP.css.remove();
    if (PIP.isVideo) PIP.el.controls = PIP.hadControls;
    PIP = null;
  };

  Object.assign(API, {
    zone,
    pip: (on) => { if (on) return !!PIP || pipOn(); pipOff(); return false; },
    sb: (id, segs) => { if (id === SB.id) SB.segs = Array.isArray(segs) ? segs : []; },
    cfg: (c) => { CFG = Object.assign(CFG, c || {}); if (location.protocol.startsWith('http')) { if (darkEl) { darkEl.remove(); darkEl = null; } darkApply(); copyApply(); } },
    dark: () => !!darkEl,
    text: () => ({ url: location.href, title: document.title, text: pageText() }),
    chapter: () => chap,
    // mode lecture des scans : vrai s'il a pu s'installer
    reader: (on) => { if (on) return !!READER || readerOn(); readerOff(); if (window.__rngArticle) window.__rngArticle.close(); return false; },
  });
})();
