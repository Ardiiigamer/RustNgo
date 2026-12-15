// RustNgo — traduction des scans (manhwa, manga, manhua, scans anglais).
// Pose le texte français par-dessus les bulles : l'image d'origine n'est jamais modifiée.
(() => {
  if (window.__rngScans) { window.__rngScans.refresh(); return; }
  const NONCE = '__NONCE__';
  // polices des bulles (latin : français, turc, anglais) ; la police chinoise est demandée à RustNgo au besoin
  const FONTS = "__FONTS__";
  // textes dans la langue de l'interface (dictionnaire joint par RustNgo)
  const __D = typeof __I18N__ === 'object' ? __I18N__ : {};
  const _t = (s, ...a) => { let i = 0; return (__D[s] || s).replace(/\{(\d?)\}/g, (m, n) => { const v = n === '' ? a[i++] : a[+n]; return v == null ? '' : v; }); };
  // langue d'arrivée (celle de l'interface, ou une autre choisie dans le panneau : le turc)
  let LANG = '__LANG__';
  let FRENCH = LANG === 'fr' || LANG.charAt(0) === '_';
  // langue écrite sur chaque bulle (majuscules turques, coupure du chinois, police)
  const htmlLang = () => (LANG === 'zh' ? 'zh-Hans' : LANG.replace(/^_/, '') || 'fr');
  const W = window.chrome && window.chrome.webview;
  if (!W) return;

  /* ---------- échanges avec RustNgo ---------- */
  let seq = 0;
  const wait = new Map();
  const send = (op, args) => new Promise((resolve) => {
    const id = ++seq;
    wait.set(id, resolve);
    const body = JSON.stringify(Object.assign({}, args || {}, { n: NONCE, id, op }));
    W.postMessage('{"rng":"scans",' + body.slice(1));
    setTimeout(() => { if (wait.delete(id)) resolve({ ok: false, error: 'délai dépassé' }); }, 180000);
  });
  const onMsg = (e) => {
    let m = e.data;
    if (typeof m === 'string') { try { m = JSON.parse(m); } catch (x) { return; } }
    if (!m || m.rng !== 'scans') return;
    const w = wait.get(m.id);
    if (w) { wait.delete(m.id); w(m); }
  };
  W.addEventListener('message', onMsg);

  /* ---------- série (pour la mémoire des noms et des corrections) ---------- */
  const series = (() => {
    let p = location.pathname.replace(/\/+$/, '');
    // lecteurs « /read/<série>/<chapitre> » (atsu.moe…) : la série est le dossier qui suit
    const seg = p.split('/').filter(Boolean);
    if (seg.length >= 3 && /^(read|reader|lecture|viewer|chapters?|chapitre)$/i.test(seg[0])) return (location.host + '/' + seg[0] + '/' + seg[1]).slice(0, 200);
    p = p.replace(/\/(?:chapter|chapitre|chap|ch|episode|ep|e|capitulo|vol)[-_]?\d+[^/]*$/i, '')
      .replace(/[-_](?:chapter|chapitre|chap|ch|episode|ep)[-_]?\d+.*$/i, '')
      .replace(/\/\d+(?:[-_.]\d+)?$/, '');
    return (location.host + p).slice(0, 200);
  })();

  /* ---------- polices ---------- */
  // FontFace à partir des octets : aucune adresse à charger, donc rien que la page puisse refuser
  const addFont = (f) => {
    try {
      if (!window.FontFace || !document.fonts) return Promise.resolve();
      const bin = atob(f.d);
      const u = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) u[i] = bin.charCodeAt(i);
      const ff = new FontFace(f.f, u, { style: f.s || 'normal', weight: f.w || '400', display: 'block' });
      document.fonts.add(ff);
      return ff.load().catch(() => {});
    } catch (e) {
      return Promise.resolve();
    }
  };
  if (!window.__rngsFonts) {
    window.__rngsFonts = true;
    (Array.isArray(FONTS) ? FONTS : []).forEach(addFont);
  }
  // police chinoise (440 Ko) : seulement quand on traduit vers le chinois, une fois par page
  let zhFont = null;
  const needZh = () => {
    if (LANG !== 'zh') return null;
    if (!zhFont) zhFont = send('font', { name: 'chinois' }).then((r) => (r && r.ok && r.d ? addFont({ f: 'RNG Chinois', d: r.d }) : null));
    return zhFont;
  };

  /* ---------- styles (préfixés pour ne pas gêner la page) ---------- */
  const css = document.createElement('style');
  css.id = 'rngs-style';
  css.textContent = `
.rngs-layer{position:absolute!important;pointer-events:none!important;z-index:2147483000!important;margin:0!important;padding:0!important;border:0!important;transform:none!important}
.rngs-layer.rngs-hide{display:none!important}
.rngs-cover{position:absolute!important;box-sizing:border-box!important}
.rngs-text{position:absolute!important;box-sizing:border-box!important;display:flex!important;align-items:center!important;justify-content:center!important;text-align:center!important;pointer-events:auto!important;cursor:text!important;line-height:1.12!important;overflow:hidden!important;overflow-wrap:break-word!important;hyphens:manual!important;-webkit-hyphens:manual!important;white-space:normal!important;letter-spacing:.01em!important;margin:0!important;padding:0!important;text-shadow:none!important}
.rngs-text>span{display:block!important;max-width:100%!important}
.rngs-text[lang|="zh"]{font-family:'RNG Chinois','Microsoft YaHei','PingFang SC','Noto Sans CJK SC','Noto Sans SC',sans-serif!important;font-style:normal!important;font-weight:400!important;text-transform:none!important;letter-spacing:0!important;line-break:strict!important;word-break:normal!important;overflow-wrap:anywhere!important}
.rngs-text[contenteditable="true"]{outline:2px dashed #4553eb!important;outline-offset:2px!important;cursor:text!important}
.rngs-dialogue{font-family:'RNG Dialogue','Comic Sans MS',sans-serif!important;text-transform:uppercase!important;font-weight:700!important}
.rngs-cri{font-family:'RNG Cri','Impact',sans-serif!important;text-transform:uppercase!important;letter-spacing:.03em!important}
.rngs-narration{font-family:'RNG Narration','Comic Sans MS',sans-serif!important;font-style:italic!important}
.rngs-libre{font-family:'RNG Dialogue','Comic Sans MS',sans-serif!important;text-transform:uppercase!important;font-weight:700!important;paint-order:stroke fill!important}
.rngs-busy{position:absolute!important;right:8px!important;top:8px!important;width:22px!important;height:22px!important;border-radius:50%!important;border:3px solid rgba(255,255,255,.7)!important;border-top-color:#4553eb!important;animation:rngs-spin .8s linear infinite!important;box-shadow:0 0 0 1px rgba(0,0,0,.25)!important}
@keyframes rngs-spin{to{transform:rotate(360deg)}}
@media (prefers-reduced-motion: reduce){.rngs-busy{animation:none!important}}`;
  (document.head || document.documentElement).appendChild(css);

  /* ---------- barre de contrôle (isolée de la page) ---------- */
  const host = document.createElement('div');
  host.id = 'rngs-ui';
  host.style.cssText = 'position:fixed!important;right:14px!important;bottom:14px!important;z-index:2147483646!important;';
  const root = host.attachShadow({ mode: 'closed' });
  root.innerHTML = `<style>
:host{all:initial}
.bar{font:13px/1.35 "Segoe UI",system-ui,sans-serif;color:#1e2257;background:#fff;border:1px solid #d9dcee;border-radius:14px;box-shadow:0 10px 30px -10px rgba(20,24,60,.45);padding:9px 11px;display:flex;flex-direction:column;gap:7px;min-width:230px;max-width:320px}
.top{display:flex;align-items:center;gap:8px}
.logo{font-weight:800;color:#4553eb}
.st{flex:1;color:#5b6086}
button,select{font:inherit;color:#1e2257;background:#eceefc;border:0;border-radius:8px;padding:5px 9px;cursor:pointer}
button:hover{background:#dfe2fb}
button.main{background:#4553eb;color:#fff}
button.x{background:none;padding:2px 6px;font-size:16px;line-height:1}
.row{display:flex;gap:6px;align-items:center;flex-wrap:wrap}
label{display:flex;gap:5px;align-items:center;color:#5b6086}
.msg{color:#b25a00}
.msg button{margin-top:6px}
.small{font-size:12px;color:#5b6086}
.bar.min{min-width:0;padding:7px 10px}
.bar.min .row,.bar.min label,.bar.min .small,.bar.min .msg{display:none}
.logo{cursor:pointer;border-radius:6px;padding:0 3px}
.logo:focus-visible{outline:2px solid #4553eb}
@media (prefers-color-scheme: dark){.bar{background:#1f2029;color:#e8eaff;border-color:#343646}.st,label,.small{color:#a3a8cc}button,select{background:#262840;color:#e8eaff}button:hover{background:#30335a}.msg{color:#ffb057}}
</style>
<div class="bar" role="region" aria-label="${_t("Traduction des scans")}">
  <div class="top"><span class="logo" id="logo" role="button" tabindex="0" title="${_t("Réduire ou agrandir")}" aria-expanded="true">文A</span><span class="st" id="st">${_t("Préparation…")}</span><button class="x" id="close" title="${_t("Arrêter la traduction")}" aria-label="${_t("Arrêter la traduction")}">×</button></div>
  <div class="row">
    <button id="orig" aria-pressed="false">${_t("Voir l'original")}</button>
    <select id="lang" aria-label="${_t("Langue des scans")}">
      <option value="">${_t("Langue : auto")}</option><option value="ko">${_t("Coréen (manhwa)")}</option><option value="ja">${_t("Japonais (manga)")}</option><option value="zh">${_t("Chinois (manhua)")}</option><option value="en">${_t("Anglais")}</option>
    </select>
  </div>
  <div class="row"><select id="to" aria-label="${_t("Traduire vers")}" title="${_t("Langue de la traduction")}">
      <option value="">${_t("Vers la langue de l'interface")}</option><option value="fr">→ Français</option><option value="en">→ English</option><option value="zh">→ 中文</option><option value="tr">→ Türkçe</option>
    </select></div>
  <div class="row"><button id="zone" title="${_t("Pour une bulle que RustNgo n'a pas traduite : entoure-la avec la souris")}">${_t("Entourer une bulle oubliée")}</button></div>
  <div class="row"><button id="page" aria-pressed="false" title="${_t("Traduit aussi les textes de la page (menus, résumés, commentaires)")}">${_t("Traduire le texte de la page")}</button></div>
  <label title="${_t("Pistes, fichiers et sous-titres affichés par les lecteurs vidéo")}"><input type="checkbox" id="subs" checked> ${_t("Sous-titres des vidéos traduits")}</label>
  ${FRENCH ? '<label><input type="checkbox" id="vous"> Vouvoiement dans cette série</label>' : '<input type="checkbox" id="vous" hidden>'}
  <label title="${_t("Les pages traduites sont gardées sur ce PC (AppData\\Local\\RustNgo) pour améliorer la traduction")}"><input type="checkbox" id="etude" checked> ${_t("Garder les pages pour améliorer")}</label>
  <div class="small">${_t("Clique sur une bulle pour corriger : RustNgo s'en souviendra pour la suite de la série.")}</div>
  <div class="msg" id="msg" hidden></div>
</div>`;
  const $ = (id) => root.getElementById(id);
  (document.body || document.documentElement).appendChild(host);

  let lang = '';
  try { lang = sessionStorage.getItem('rngScansLang') || ''; } catch (e) {}
  $('lang').value = lang;
  let showOriginal = false;

  /* ---------- images à traduire ---------- */
  const imgs = new Map(); // img → { state, src, layer, data }
  let inflight = 0, done = 0, failed = 0, lastError = '', missing = null;
  const queue = [];

  const eligible = (img) => {
    if (!img.isConnected || img.closest('#rngs-ui')) return false;
    const r = img.getBoundingClientRect();
    if (r.width < 180 || r.height < 120) return false;
    if (img.naturalWidth && (img.naturalWidth < 250 || img.naturalHeight < 200)) return false;
    const src = img.currentSrc || img.src || '';
    return /^(https?:|blob:|data:image)/.test(src);
  };

  const setStatus = () => {
    const total = [...imgs.values()].length;
    let t;
    if (missing) t = _t('Lecture du texte à installer');
    else if (inflight || queue.length) t = _t('Traduction… {}/{} image{}', done, total, total > 1 ? 's' : '');
    else if (!total) t = _t('Aucune page de scan trouvée ici');
    else t = _t('{}/{} image{} traduite{}', done, total, total > 1 ? 's' : '', done > 1 ? 's' : '');
    if (failed && !inflight && !queue.length && !missing) t += _t(' · {} en échec', failed);
    $('st').textContent = t;
  };

  const showMsg = (html) => {
    const m = $('msg');
    if (!html) { m.hidden = true; m.textContent = ''; return; }
    m.hidden = false;
    m.innerHTML = html;
  };

  const consider = (img) => {
    if (!eligible(img)) return;
    const src = img.currentSrc || img.src;
    const st = imgs.get(img);
    if (st && st.src === src) return;
    if (st && st.layer) st.layer.remove();
    imgs.set(img, { state: 'queued', src, layer: null });
    // image réutilisée par le lecteur (nouvelle page dans le même cadre) : sans ce
    // désabonnement, l'observateur ne redit pas qu'elle est à l'écran et elle attendrait
    io.unobserve(img);
    io.observe(img);
    setStatus();
  };
  // proche de l'écran (une hauteur et demie au-dessus, trois et demie en dessous)
  const near = (img) => {
    const r = img.getBoundingClientRect();
    const vh = innerHeight || 800;
    return r.width > 0 && r.height > 0 && r.bottom > -1.5 * vh && r.top < 3.5 * vh;
  };

  // on traduit ce qui approche de l'écran, dans l'ordre de la page
  const io = new IntersectionObserver((entries) => {
    for (const e of entries) {
      if (!e.isIntersecting) continue;
      const st = imgs.get(e.target);
      if (st && st.state === 'queued' && !queue.includes(e.target)) queue.push(e.target);
    }
    queue.sort((a, b) => (a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1));
    pump();
  }, { rootMargin: '150% 0px 250% 0px' });

  const scan = () => { for (const img of document.images) consider(img); };
  const mo = new MutationObserver((list) => {
    let any = false;
    for (const r of list) {
      if (r.type === 'attributes' && r.target.tagName === 'IMG') { consider(r.target); any = true; }
      for (const n of r.addedNodes || []) if (n.nodeType === 1) { any = true; }
      if (r.removedNodes && r.removedNodes.length) gone = true;
    }
    if (any) scanSoon();
    if (gone) { gone = false; clearTimeout(sweepTimer); sweepTimer = setTimeout(() => sweep(), 120); }
  });
  let gone = false, sweepTimer = 0;
  let scanTimer = 0;
  const scanSoon = () => { clearTimeout(scanTimer); scanTimer = setTimeout(scan, 300); };
  const onLoad = (e) => { if (e.target && e.target.tagName === 'IMG') consider(e.target); };

  /* ---------- envoi d'une image ---------- */
  const sameOrigin = (u) => { try { return new URL(u, location.href).origin === location.origin; } catch (e) { return false; } };
  const canvasData = (img) => {
    try {
      const c = document.createElement('canvas');
      c.width = img.naturalWidth; c.height = img.naturalHeight;
      if (!c.width || !c.height || c.height > 32000) return null;
      c.getContext('2d').drawImage(img, 0, 0);
      return c.toDataURL('image/jpeg', 0.92);
    } catch (e) { return null; } // image d'un autre site : RustNgo la télécharge lui-même
  };
  // Image AVIF : Windows ne la lit pas sans l'extension AV1, le moteur de l'onglet si.
  // L'onglet la décode et la rend à RustNgo en JPEG de très bonne qualité.
  const toDataURL = (blob) => new Promise((ok) => {
    const fr = new FileReader();
    fr.onload = () => ok(fr.result);
    fr.onerror = () => ok(null);
    fr.readAsDataURL(blob);
  });
  const toJpeg = async (blob) => {
    const bmp = await createImageBitmap(blob);
    if (!bmp.width || !bmp.height || bmp.height > 32000) { bmp.close(); return null; }
    const c = new OffscreenCanvas(bmp.width, bmp.height);
    c.getContext('2d').drawImage(bmp, 0, 0);
    bmp.close();
    return c.convertToBlob({ type: 'image/jpeg', quality: 0.95 });
  };
  const isAvif = (h) => h.length >= 12 && h[4] === 0x66 && h[5] === 0x74 && h[6] === 0x79 && h[7] === 0x70 && h[8] === 0x61 && h[9] === 0x76 && h[10] === 0x69;
  const fromAvif = async (b64) => {
    try {
      const bin = atob(b64);
      const u = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) u[i] = bin.charCodeAt(i);
      const jpg = await toJpeg(new Blob([u], { type: 'image/avif' }));
      return jpg ? await toDataURL(jpg) : null;
    } catch (e) { return null; }
  };
  // L'image telle que la page l'a déjà reçue, quand son serveur autorise la page à la relire
  // (atsu.moe…) : RustNgo n'a pas à la retélécharger. Un serveur qui refuse est noté et n'est
  // plus sollicité : RustNgo télécharge alors lui-même.
  const noCors = new Set();
  const pageBytes = async (src) => {
    let host = '';
    try { host = new URL(src).host; } catch (e) { return null; }
    if (!/^https?:/.test(src) || noCors.has(host)) return null;
    const ctl = new AbortController();
    const t = setTimeout(() => ctl.abort(), 8000);
    try {
      const res = await fetch(src, { mode: 'cors', credentials: 'omit', cache: 'force-cache', signal: ctl.signal });
      if (!res.ok) return null;
      let blob = await res.blob();
      if (!blob.size || blob.size > 25e6) return null;
      if (isAvif(new Uint8Array(await blob.slice(0, 12).arrayBuffer())) || /avif/i.test(blob.type)) {
        blob = await toJpeg(blob);
        if (!blob) return null;
      }
      return await toDataURL(blob);
    } catch (e) {
      if (!ctl.signal.aborted) noCors.add(host);
      return null;
    } finally {
      clearTimeout(t);
    }
  };
  const sendImg = async (args) => {
    const r = await send('img', args);
    if (r.ok || !r.avif) return r;
    const data = await fromAvif(r.avif);
    return data ? send('img', Object.assign({}, args, { data })) : { ok: false, error: 'image AVIF illisible' };
  };

  async function translate(img) {
    const st = imgs.get(img);
    if (!st) return;
    st.state = 'busy';
    const spin = document.createElement('div');
    spin.className = 'rngs-busy';
    const layer = place(img, st);
    layer.appendChild(spin);
    const src = st.src;
    // RustNgo télécharge l'image lui-même ; la page ne la recopie que si c'est impossible
    const local = src.startsWith('blob:') || src.startsWith('data:');
    let r;
    if (local) {
      if (!img.complete) await new Promise((ok) => img.addEventListener('load', ok, { once: true }));
      const data = canvasData(img);
      r = data ? await send('img', { url: src.startsWith('http') ? src : '', data, lang, series }) : await send('img', { url: src, lang, series });
    } else {
      // déjà traduite ? sinon l'image vient de la page (ou, à défaut, RustNgo la télécharge)
      r = await send('img', { url: src, lang, series, ask: true });
      if (!r.ok && r.need) {
        const data = await pageBytes(src);
        r = data ? await send('img', { url: src, data, lang, series }) : await sendImg({ url: src, lang, series });
      }
      if (!r.ok && img.complete) {
        const data = canvasData(img);
        if (data) r = await send('img', { url: '', data, lang, series });
      }
    }
    spin.remove();
    if (imgs.get(img) !== st) return; // image remplacée entre-temps
    if (r.missing) {
      st.state = 'queued';
      needInstall(r.missing, r.lang);
      return;
    }
    if (!r.ok) {
      st.state = 'error';
      st.errs = (st.errs || 0) + 1;
      st.errAt = Date.now();
      failed++;
      lastError = r.error || 'erreur';
      layer.title = _t('Traduction impossible : {}', lastError);
      setStatus();
      return;
    }
    st.state = 'done';
    st.data = r;
    done++;
    render(img, st);
    setStatus();
    // scans déjà dans la langue de RustNgo : on le dit une fois, sans rien poser sur les images
    if (r.same && !sameSaid) {
      sameSaid = true;
      say(_t('Ces scans sont déjà dans la langue de RustNgo : rien à traduire. Choisis la langue des scans dans le menu si elle est mal reconnue.'));
    }
    // Google n'a pas répondu pour certaines bulles : nouvel essai un peu plus tard
    if (r.pending > 0 && (st.retries || 0) < 6) {
      st.retries = (st.retries || 0) + 1;
      say(_t('Google ne répond pas pour l’instant : {} bulle(s) seront traduites dans un moment.', r.pending));
      setTimeout(() => {
        if (imgs.get(img) !== st || st.state !== 'done') return;
        st.state = 'queued';
        done--;
        queue.push(img);
        pump();
      }, 30000 * st.retries);
    }
  }

  /* ---------- texte de la page ---------- */
  const PT = { on: false, orig: new Map(), queue: new Set(), busy: false, io: null, mo: null };
  const SKIP = 'script,style,noscript,textarea,input,select,option,code,pre,kbd,samp,var,svg,math,[contenteditable=""],[contenteditable="true"],[translate="no"],.notranslate,#rngs-ui,.rngs-layer';
  const textOk = (n) => {
    const p = n.parentElement;
    const t = n.nodeValue;
    return !!p && !!t && t.trim().length > 1 && /\p{L}{2}/u.test(t) && !p.closest(SKIP);
  };
  const collect = (root) => {
    const out = [];
    const w = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
      acceptNode: (n) => (textOk(n) && !PT.orig.has(n) ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_REJECT),
    });
    let n;
    while ((n = w.nextNode())) out.push(n);
    return out;
  };
  const watchNodes = (nodes) => {
    for (const n of nodes) {
      const p = n.parentElement;
      if (!p) continue;
      (p.__rngTx || (p.__rngTx = [])).push(n);
      PT.io.observe(p);
    }
  };
  async function pumpPage() {
    if (PT.busy || !PT.on) return;
    PT.busy = true;
    try {
      while (PT.on && PT.queue.size) {
        const nodes = [];
        let len = 0;
        for (const n of PT.queue) {
          PT.queue.delete(n);
          if (!n.isConnected || PT.orig.has(n)) continue;
          nodes.push(n);
          len += n.nodeValue.length;
          if (nodes.length >= 60 || len > 3500) break;
        }
        if (!nodes.length) continue;
        const r = await send('texts', { texts: nodes.map((n) => n.nodeValue.replace(/\s+/g, ' ').trim()) });
        if (!r || !r.ok || !r.out) {
          say(_t('Traduction de la page indisponible pour l’instant.'));
          nodes.forEach((n) => PT.queue.add(n));
          break;
        }
        nodes.forEach((n, i) => {
          const fr = r.out[i];
          if (!fr || !n.isConnected) return;
          const v = n.nodeValue;
          PT.orig.set(n, v);
          n.nodeValue = v.match(/^\s*/)[0] + fr + v.match(/\s*$/)[0];
        });
      }
    } finally {
      PT.busy = false;
    }
  }
  function startPage() {
    if (PT.on) return;
    PT.on = true;
    $('page').setAttribute('aria-pressed', 'true');
    $('page').textContent = _t('Texte de la page : original');
    PT.io = new IntersectionObserver((es) => {
      for (const e of es) {
        if (!e.isIntersecting) continue;
        const p = e.target;
        PT.io.unobserve(p);
        for (const n of p.__rngTx || []) PT.queue.add(n);
        p.__rngTx = null;
      }
      pumpPage();
    }, { rootMargin: '600px 0px' });
    watchNodes(collect(document.body));
    PT.mo = new MutationObserver((recs) => {
      if (!PT.on) return;
      for (const r of recs) {
        for (const a of r.addedNodes) {
          if (a.nodeType === 1) { if (!a.closest || !a.closest('#rngs-ui,.rngs-layer')) watchNodes(collect(a)); }
          else if (a.nodeType === 3 && textOk(a) && !PT.orig.has(a)) watchNodes([a]);
        }
      }
    });
    PT.mo.observe(document.body, { childList: true, subtree: true });
  }
  function stopPage() {
    if (!PT.on) return;
    PT.on = false;
    if (PT.io) PT.io.disconnect();
    if (PT.mo) PT.mo.disconnect();
    for (const [n, v] of PT.orig) if (n.isConnected) n.nodeValue = v;
    PT.orig.clear();
    PT.queue.clear();
    $('page').setAttribute('aria-pressed', 'false');
    $('page').textContent = _t('Traduire le texte de la page');
  }
  $('page').onclick = () => (PT.on ? stopPage() : startPage());
  // page dans une autre langue que celle de RustNgo : son texte est traduit d'office
  try {
    const hl = (document.documentElement.getAttribute('lang') || '').toLowerCase();
    if (hl && !hl.startsWith(FRENCH ? 'fr' : LANG)) setTimeout(startPage, 400);
  } catch (e) {}

  /* ---------- bulle oubliée : entourée à la main ---------- */
  let sayTimer = 0;
  const say = (t) => {
    const m = $('msg');
    clearTimeout(sayTimer);
    if (!t) { if (m.dataset.zone) { m.hidden = true; m.textContent = ''; delete m.dataset.zone; } return; }
    m.hidden = false;
    m.textContent = t;
    m.dataset.zone = '1';
    sayTimer = setTimeout(() => say(''), 6000);
  };
  let picking = null;
  const endPick = () => {
    if (!picking) return;
    picking.ov.remove();
    document.removeEventListener('keydown', picking.esc, true);
    picking = null;
    $('zone').textContent = _t('Entourer une bulle oubliée');
  };
  const imageAt = (x, y) => {
    for (const el of document.elementsFromPoint(x, y)) {
      if (el.tagName === 'IMG' && imgs.has(el)) return el;
    }
    // image sous un calque du lecteur : on cherche par position
    for (const img of imgs.keys()) {
      const r = img.getBoundingClientRect();
      if (x >= r.left && x <= r.right && y >= r.top && y <= r.bottom) return img;
    }
    return null;
  };
  async function translateZone(img, rect) {
    const st = imgs.get(img);
    if (!st) return;
    const r = img.getBoundingClientRect();
    const nw = (st.data && st.data.w) || img.naturalWidth, nh = (st.data && st.data.h) || img.naturalHeight;
    const kx = nw / r.width, ky = nh / r.height;
    const zone = [Math.max(0, (rect.x - r.left) * kx), Math.max(0, (rect.y - r.top) * ky), rect.w * kx, rect.h * ky].map((v) => Math.round(v));
    const layer = place(img, st);
    const spin = document.createElement('div');
    spin.className = 'rngs-busy';
    layer.appendChild(spin);
    say(_t('Lecture de la bulle entourée…'));
    const src = st.src;
    let res;
    if (src.startsWith('blob:') || src.startsWith('data:')) {
      const data = canvasData(img);
      res = await send('img', { url: '', data, lang, series, zone });
    } else {
      res = await sendImg({ url: src, lang, series, zone });
      if (!res.ok && img.complete) {
        const data = canvasData(img);
        if (data) res = await send('img', { url: '', data, lang, series, zone });
      }
    }
    spin.remove();
    if (imgs.get(img) !== st) return;
    if (!res.ok || !res.blocks || !res.blocks.length) {
      say(_t('Aucun texte lu dans cette zone. Entoure la bulle d’un peu plus large.'));
      return;
    }
    if (!st.data) { st.data = { w: res.w, h: res.h, lang: res.lang, blocks: [] }; st.state = 'done'; }
    st.data.blocks = (st.data.blocks || []).concat(res.blocks);
    render(img, st);
    say('');
  }
  $('zone').onclick = () => {
    if (picking) return endPick();
    const ov = document.createElement('div');
    ov.style.cssText = 'position:fixed!important;inset:0!important;z-index:2147483645!important;cursor:crosshair!important;background:rgba(20,24,60,.12)!important;';
    const box = document.createElement('div');
    box.style.cssText = 'position:fixed!important;border:2px dashed #4553eb!important;background:rgba(69,83,235,.12)!important;display:none;pointer-events:none!important;border-radius:6px!important;';
    const tip = document.createElement('div');
    tip.textContent = 'Entoure la bulle à traduire (Échap pour annuler)';
    tip.style.cssText = 'position:fixed!important;top:12px!important;left:50%!important;transform:translateX(-50%)!important;font:600 13px "Segoe UI",system-ui,sans-serif!important;color:#fff!important;background:#4553eb!important;padding:6px 12px!important;border-radius:9px!important;pointer-events:none!important;';
    ov.append(box, tip);
    let a = null;
    ov.addEventListener('pointerdown', (e) => {
      a = { x: e.clientX, y: e.clientY };
      ov.setPointerCapture(e.pointerId);
      e.preventDefault();
    });
    ov.addEventListener('pointermove', (e) => {
      if (!a) return;
      const x = Math.min(a.x, e.clientX), y = Math.min(a.y, e.clientY);
      Object.assign(box.style, { display: 'block', left: x + 'px', top: y + 'px', width: Math.abs(e.clientX - a.x) + 'px', height: Math.abs(e.clientY - a.y) + 'px' });
    });
    ov.addEventListener('pointerup', (e) => {
      if (!a) return;
      const rect = { x: Math.min(a.x, e.clientX), y: Math.min(a.y, e.clientY), w: Math.abs(e.clientX - a.x), h: Math.abs(e.clientY - a.y) };
      a = null;
      endPick();
      if (rect.w < 12 || rect.h < 8) return;
      const img = imageAt(rect.x + rect.w / 2, rect.y + rect.h / 2);
      if (!img) { say('Pas d\'image de scan à cet endroit.'); return; }
      translateZone(img, rect);
    });
    // la molette fait toujours défiler la page pendant qu'on choisit
    ov.addEventListener('wheel', (e) => { window.scrollBy(0, e.deltaY); }, { passive: true });
    const esc = (e) => { if (e.key === 'Escape') { e.stopPropagation(); endPick(); } };
    document.addEventListener('keydown', esc, true);
    (document.body || document.documentElement).appendChild(ov);
    picking = { ov, esc };
    $('zone').textContent = _t('Annuler');
  };

  function pump() {
    while (inflight < 2 && queue.length && !missing) {
      const img = queue.shift();
      const st = imgs.get(img);
      if (!st || st.state !== 'queued') continue;
      inflight++;
      setStatus();
      translate(img).finally(() => { inflight--; setStatus(); pump(); });
    }
  }

  /* ---------- calque posé sur l'image ---------- */
  function place(img, st) {
    if (!st.layer) {
      st.layer = document.createElement('div');
      st.layer.className = 'rngs-layer' + (showOriginal ? ' rngs-hide' : '');
    }
    const parent = img.offsetParent && img.offsetParent !== document.body && img.offsetParent !== document.documentElement ? img.offsetParent : document.body;
    if (st.layer.parentNode !== parent) parent.appendChild(st.layer);
    position(img, st);
    return st.layer;
  }

  function position(img, st) {
    const L = st.layer;
    if (!L || !img.isConnected) return;
    const r = img.getBoundingClientRect();
    // image masquée par le lecteur : sa traduction aussi
    L.style.setProperty('visibility', r.width < 2 || r.height < 2 ? 'hidden' : 'visible', 'important');
    const parent = L.parentNode;
    let x, y;
    if (parent === document.body) {
      x = r.left + window.scrollX; y = r.top + window.scrollY;
      const bs = getComputedStyle(document.body);
      if (bs.position !== 'static') { const br = document.body.getBoundingClientRect(); x = r.left - br.left; y = r.top - br.top; }
    } else {
      const pr = parent.getBoundingClientRect();
      x = r.left - pr.left + parent.scrollLeft - parent.clientLeft;
      y = r.top - pr.top + parent.scrollTop - parent.clientTop;
    }
    // l'image peut avoir une bordure ou une marge intérieure
    const cs = getComputedStyle(img);
    const pl = parseFloat(cs.paddingLeft) + parseFloat(cs.borderLeftWidth), pt = parseFloat(cs.paddingTop) + parseFloat(cs.borderTopWidth);
    const pw = r.width - pl - parseFloat(cs.paddingRight) - parseFloat(cs.borderRightWidth);
    const ph = r.height - pt - parseFloat(cs.paddingBottom) - parseFloat(cs.borderBottomWidth);
    L.style.setProperty('left', (x + pl) + 'px', 'important');
    L.style.setProperty('top', (y + pt) + 'px', 'important');
    L.style.setProperty('width', pw + 'px', 'important');
    L.style.setProperty('height', ph + 'px', 'important');
    if (st.data && st.drawnW !== Math.round(pw)) render(img, st);
  }

  const rgb = (c) => `rgb(${c[0]},${c[1]},${c[2]})`;

  // Cadres où poser le texte dans la bulle retrouvée, centrés sur elle et loin de son trait :
  // un encadré garde une petite marge ; dans un ovale, des rectangles inscrits plus ou moins larges
  // (une ligne longue ou plusieurs lignes courtes), le plus lisible est gardé.
  function shapeBoxes(s) {
    if (!s.bubble || !s.shape) return null;
    const [x, y, w, h] = s.shape;
    if (w < 8 || h < 8) return null;
    const cx = x + w / 2, cy = y + h / 2;
    if (s.kind === 'narration' || (s.fill || 0) >= 0.96) {
      const m = Math.max(3, Math.min(w, h) * 0.08);
      return [[x + m, y + m, w - 2 * m, h - 2 * m]];
    }
    // bulle hérissée : ses pointes rentrent vers le centre, il faut plus de marge
    const r = s.kind === 'cri' ? 0.8 : 0.9;
    const a = (w / 2) * r, b = (h / 2) * r;
    return [45, 35, 55, 25, 65].map((deg) => {
      const t = (deg * Math.PI) / 180, hw = a * Math.cos(t), hh = b * Math.sin(t);
      return [cx - hw, cy - hh, 2 * hw, 2 * hh];
    });
  }

  function fit(el, maxSize) {
    // plus grande taille de police qui tient dans la bulle
    const fits = () => el.scrollHeight <= el.clientHeight + 1 && el.scrollWidth <= el.clientWidth + 1;
    const size = (v) => el.style.setProperty('font-size', v + 'px', 'important');
    const search = () => {
      let lo = Math.max(4, Math.min(6, maxSize * 0.6)), hi = Math.max(lo + 1, Math.min(maxSize, 64));
      size(hi);
      if (fits()) return hi;
      while (hi - lo > 0.5) {
        const mid = (lo + hi) / 2;
        size(mid);
        if (fits()) lo = mid; else hi = mid;
      }
      // le texte ne sort jamais de la bulle : on descend encore s'il le faut
      let f = lo;
      size(f);
      while (!fits() && f > 3) { f -= 0.5; size(f); }
      return f;
    };
    // d'abord sans couper les mots (« Namgung'un », « incompréhensiblement ») ; la coupure dans
    // le mot ne sert que si le garder entier obligerait à écrire bien plus petit
    if (/^zh/.test(el.lang || '')) { search(); return; }
    el.style.setProperty('overflow-wrap', 'normal', 'important');
    const whole = search();
    el.style.setProperty('overflow-wrap', 'break-word', 'important');
    const cut = search();
    if (whole >= cut * 0.8) {
      el.style.setProperty('overflow-wrap', 'normal', 'important');
      size(whole);
    }
  }

  function render(img, st) {
    const L = st.layer, d = st.data;
    if (!L || !d || !d.blocks) return;
    const box = L.getBoundingClientRect();
    const k = (box.width || img.getBoundingClientRect().width) / (d.w || img.naturalWidth || 1);
    st.drawnW = Math.round(box.width);
    L.querySelectorAll('.rngs-cover,.rngs-text').forEach((n) => n.remove());
    d.blocks.forEach((b, i) => {
      const s = b.style;
      const cover = document.createElement('div');
      cover.className = 'rngs-cover';
      const [cx, cy, cw, ch] = s.cover;
      // même couleur que la bulle : la forme ne se voit pas, seuls les coins comptent (lettres d'origine)
      let rad = s.kind === 'narration' ? '2px' : '10%';
      let [vx, vy, vw, vh] = [cx, cy, cw, ch];
      // bulle unie retrouvée : tout son intérieur est repeint (aussi les points de suspension ou les bouts
      // de lettres que la lecture n'a pas vus), sans toucher au trait
      if (s.bubble && s.shape && !s.shade && s.kind !== 'libre') {
        const [sx, sy, sw, sh] = s.shape;
        const rect = s.kind === 'narration' || (s.fill || 0) >= 0.96;
        const r = rect ? 0.97 : s.kind === 'cri' ? 0.84 : 0.96;
        [vx, vy, vw, vh] = [sx + (sw * (1 - r)) / 2, sy + (sh * (1 - r)) / 2, sw * r, sh * r];
        rad = rect ? '4px' : '50%';
      }
      cover.style.cssText = `left:${vx * k}px!important;top:${vy * k}px!important;width:${vw * k}px!important;height:${vh * k}px!important;background:${s.shade ? `linear-gradient(to right,${rgb(s.shade[2])},${rgb(s.shade[3])})` : rgb(s.bg)}!important;border-radius:${rad}!important;`;
      if (s.kind === 'libre') cover.style.setProperty('filter', 'blur(2px)', 'important');
      if (s.shade) {
        // ombre de la bulle : le haut fondu sur le bas, chaque bord allant d'un coin à l'autre
        const top = document.createElement('div');
        top.style.cssText = `position:absolute!important;inset:0!important;border-radius:inherit!important;background:linear-gradient(to right,${rgb(s.shade[0])},${rgb(s.shade[1])})!important;-webkit-mask-image:linear-gradient(to bottom,#000,transparent)!important;mask-image:linear-gradient(to bottom,#000,transparent)!important;`;
        cover.appendChild(top);
      }
      L.appendChild(cover);
      const t = document.createElement('div');
      t.className = 'rngs-text rngs-' + (['dialogue', 'cri', 'narration', 'libre'].includes(s.kind) ? s.kind : 'dialogue');
      t.lang = htmlLang();
      const zh = LANG === 'zh';
      // zone de texte : l'intérieur de la bulle, au moins la zone d'origine
      let [ax, ay, aw, ah] = s.area;
      const x0 = Math.min(ax, cx), y0 = Math.min(ay, cy), x1 = Math.max(ax + aw, cx + cw), y1 = Math.max(ay + ah, cy + ch);
      [ax, ay, aw, ah] = [x0, y0, x1 - x0, y1 - y0];
      const pad = Math.max(2, Math.min(aw, ah) * k * 0.06);
      t.style.cssText = `left:${ax * k}px!important;top:${ay * k}px!important;width:${aw * k}px!important;height:${ah * k}px!important;padding:${pad}px!important;color:${rgb(s.fg)}!important;`;
      if (s.kind === 'cri' && !s.outline) {
        t.style.setProperty('color', rgb(s.fg), 'important');
      }
      if (s.outline) {
        const sw = Math.max(1.5, b.size * k * 0.09);
        t.style.setProperty('-webkit-text-stroke', `${sw}px ${rgb(s.outline)}`, 'important');
      }
      // même graisse que l'original : gras seulement si les lettres d'origine le sont
      if (s.kind === 'dialogue' || s.kind === 'libre') {
        if (s.bold) t.style.setProperty('font-weight', '700', 'important');
        else {
          if (!zh) t.style.setProperty('font-family', "'RNG Texte','Comic Sans MS',sans-serif", 'important');
          t.style.setProperty('font-weight', '400', 'important');
        }
      } else if (s.bold && s.kind !== 'cri') t.style.setProperty('font-weight', '700', 'important');
      const span = document.createElement('span');
      span.textContent = b.fr;
      t.appendChild(span);
      t.title = _t('Original : {}', b.src) + (b.raw && b.raw !== b.fr ? '\n' + _t('Premier jet : {}', b.raw) : '') + '\n(' + (b.from === 'memoire' ? _t('ta correction') : b.from === 'maison' ? _t('adaptation maison') : 'Google') + ') — ' + _t('clique pour corriger');
      t.dataset.i = String(i);
      for (const ev of ['pointerdown', 'mousedown', 'click', 'dblclick', 'touchstart']) t.addEventListener(ev, (e) => e.stopPropagation());
      t.addEventListener('click', () => edit(img, st, i, t));
      L.appendChild(t);
      // taille de départ : environ la taille des caractères d'origine
      // jamais plus gros que l'original (une petite note reste une petite note)
      // la hauteur lue est celle des capitales : en capitales, la police doit être ~1,35 fois plus grande
      const upperKind = s.kind !== 'narration';
      const orig = b.size * k * (upperKind ? 1.35 : 1.0);
      const start = Math.max(Math.min(9, orig * 1.1), orig * (s.kind === 'cri' ? 1.15 : 1.0));
      const boxes = shapeBoxes(s);
      const size = () => parseFloat(t.style.getPropertyValue('font-size')) || 0;
      const put = (r) => {
        t.style.setProperty('left', r[0] * k + 'px', 'important');
        t.style.setProperty('top', r[1] * k + 'px', 'important');
        t.style.setProperty('width', r[2] * k + 'px', 'important');
        t.style.setProperty('height', r[3] * k + 'px', 'important');
      };
      const place = () => {
        if (boxes) {
          // bulle retrouvée : le cadre qui donne les plus grandes lettres, centré dans la bulle
          t.style.setProperty('padding', '0px', 'important');
          let best = null, bestSize = -1;
          for (const r of boxes) {
            put(r);
            fit(t, start);
            if (size() > bestSize + 0.25) { best = r; bestSize = size(); }
          }
          put(best);
          fit(t, start);
          if (bestSize >= Math.min(9, start * 0.6)) return;
          t.style.setProperty('padding', pad + 'px', 'important');
        }
        t.style.setProperty('left', ax * k + 'px', 'important');
        t.style.setProperty('top', ay * k + 'px', 'important');
        t.style.setProperty('width', aw * k + 'px', 'important');
        t.style.setProperty('height', ah * k + 'px', 'important');
        fit(t, start);
        // le français est plus long : s'il devient trop petit, on utilise toute la bulle (sans en sortir)
        if (parseFloat(t.style.getPropertyValue('font-size')) < Math.min(10, start * 0.7) && s.outer) {
          const [ox, oy, ow, oh] = s.outer;
          const X0 = Math.min(ax, ox), Y0 = Math.min(ay, oy), X1 = Math.max(ax + aw, ox + ow), Y1 = Math.max(ay + ah, oy + oh);
          t.style.setProperty('left', X0 * k + 'px', 'important');
          t.style.setProperty('top', Y0 * k + 'px', 'important');
          t.style.setProperty('width', (X1 - X0) * k + 'px', 'important');
          t.style.setProperty('height', (Y1 - Y0) * k + 'px', 'important');
          fit(t, start);
        }
      };
      place();
      // les polices arrivent parfois après le premier calcul : on remesure une fois chargées
      if (document.fonts && document.fonts.status !== 'loaded') document.fonts.ready.then(() => { if (t.isConnected && !t.isContentEditable) place(); });
      const zhReady = zh && needZh();
      if (zhReady) zhReady.then(() => { if (t.isConnected && !t.isContentEditable) place(); });
    });
  }

  /* ---------- correction d'une bulle ---------- */
  function edit(img, st, i, el) {
    if (el.isContentEditable) return;
    const b = st.data.blocks[i];
    const before = b.fr;
    el.contentEditable = 'true';
    el.focus();
    const sel = window.getSelection();
    const range = document.createRange();
    range.selectNodeContents(el);
    sel.removeAllRanges(); sel.addRange(range);
    const finish = async (save) => {
      el.removeEventListener('keydown', onKey);
      el.removeEventListener('blur', onBlur);
      el.contentEditable = 'false';
      // tel que tapé (sans les capitales d'affichage), avec la typographie française
      const typed = el.textContent.replace(/\s+/g, ' ').trim().replace(/\.\.\./g, '…');
      const fr = !FRENCH ? typed : typed
        .replace(/\s*([?!;]+)/g, '\u202F$1').replace(/\s*:/g, '\u00A0:')
        .replace(/[“"]\s*([^”"]+?)\s*[”"]/g, '«\u00A0$1\u00A0»').replace(/^\u202F/, '');
      if (!save || !fr || fr === before) { el.firstChild && (el.firstChild.textContent = before); return; }
      // même bulle ailleurs dans la page : corrigée aussi
      for (const s2 of imgs.values()) {
        if (!s2.data || !s2.data.blocks) continue;
        let changed = false;
        for (const bb of s2.data.blocks) if (bb.src === b.src) { bb.fr = fr; bb.from = 'memoire'; changed = true; }
        if (changed && s2.layer) { const im = [...imgs.entries()].find(([, v]) => v === s2); if (im) render(im[0], s2); }
      }
      send('correct', { src: b.src, before, fr, series });
    };
    const onKey = (e) => {
      e.stopPropagation();
      if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); finish(true); }
      if (e.key === 'Escape') { e.preventDefault(); finish(false); }
    };
    const onBlur = () => finish(true);
    el.addEventListener('keydown', onKey);
    el.addEventListener('blur', onBlur);
  }

  /* ---------- lecture du texte à installer dans Windows ---------- */
  let sameSaid = false;
  const names = { ko: _t('le coréen'), ja: _t('le japonais'), zh: _t('le chinois'), en: _t('l’anglais') };
  let HINT = '';
  function needInstall(miss, want) {
    const list = want ? [want] : miss.filter((l) => l !== 'en');
    missing = list.length ? list : miss;
    setStatus();
    // Linux : Tesseract et ses langues s'installent avec le gestionnaire de paquets
    if (HINT) {
      showMsg(`${_t('Pour lire {}, installe Tesseract et la langue dans un terminal :', missing.map((l) => names[l] || l).join(', '))}<br><code style="user-select:all">${HINT.replace(/[<&]/g, '')}</code><br><button class="main" id="inst">${_t("C'est installé")}</button>`);
      const b0 = $('inst');
      if (b0) b0.onclick = () => { b0.disabled = true; showMsg(_t('Vérification…')); poll(50); };
      return;
    }
    showMsg(`${_t('Windows ne sait pas encore lire {}. Il faut l’ajouter une fois (quelques Mo).', missing.map((l) => names[l] || l).join(', '))}<br><button class="main" id="inst">${_t('Installer la lecture')}</button>`);
    const b = $('inst');
    if (b) b.onclick = async () => {
      b.disabled = true;
      const r = await send('install', { langs: missing });
      if (!r.started) { showMsg(_t('Installation annulée. Tu peux réessayer, puis accepter la demande de Windows.') + '<br><button class="main" id="inst">' + _t('Installer la lecture') + '</button>'); needInstall(missing, want); return; }
      showMsg(_t('Installation en cours : accepte la demande de Windows, puis patiente une minute…'));
      poll(0);
    };
  }
  async function poll(n) {
    const r = await send('check', {});
    const ok = r.available && missing && missing.every((l) => r.available.includes(l));
    if (ok) {
      missing = null;
      showMsg('');
      for (const [img, st] of imgs) if (st.state === 'queued') { if (!queue.includes(img)) queue.push(img); }
      pump();
      setStatus();
      return;
    }
    if (n < 60) setTimeout(() => poll(n + 1), 5000);
    else showMsg(_t('L’installation prend du temps. Redémarre RustNgo quand Windows aura fini.'));
  }

  /* ---------- contrôles ---------- */
  $('orig').onclick = () => {
    showOriginal = !showOriginal;
    $('orig').textContent = showOriginal ? _t('Voir la traduction') : _t("Voir l'original");
    $('orig').setAttribute('aria-pressed', String(showOriginal));
    for (const st of imgs.values()) if (st.layer) st.layer.classList.toggle('rngs-hide', showOriginal);
  };
  const retranslateAll = () => {
    done = 0; failed = 0;
    for (const [img, st] of imgs) {
      if (st.layer) { st.layer.remove(); st.layer = null; }
      st.state = 'queued'; st.data = null;
      io.unobserve(img); io.observe(img);
    }
    setStatus();
  };
  $('lang').onchange = () => {
    lang = $('lang').value;
    try { sessionStorage.setItem('rngScansLang', lang); } catch (e) {}
    missing = null; showMsg('');
    retranslateAll();
  };
  $('etude').onchange = () => { send('etude', { on: $('etude').checked }); };
  $('subs').onchange = () => { send('subs', { on: $('subs').checked }); };
  // une langue sans traducteur sur le PC (turc) avec le réglage « traducteur du PC seulement »
  const targetNote = (r) => showMsg(r && r.offline === false && r.localOnly ? _t("Le traducteur du PC ne connaît pas cette langue : règle le service de traduction sur Auto ou Google (Réglages > Performances).") : '');
  // nouvelle langue d'arrivée : les bulles et le texte de la page sont retraduits, sans recharger
  const applyLang = (code) => {
    if (code) { LANG = code; FRENCH = LANG === 'fr'; }
    missing = null;
    retranslateAll();
    if (PT.on) { stopPage(); startPage(); }
  };
  $('to').onchange = async () => {
    const r = await send('target', { code: $('to').value });
    targetNote(r);
    applyLang(r && r.lang);
  };
  send('check', {}).then((r) => {
    if (r && typeof r.target === 'string') $('to').value = r.target;
    if (r) targetNote(r);
    if (r && typeof r.hint === 'string') HINT = r.hint;
    if (r && typeof r.etude === 'boolean') $('etude').checked = r.etude;
    if (r && typeof r.subs === 'boolean') $('subs').checked = r.subs;
  });
  $('vous').onchange = async () => { await send('vous', { on: $('vous').checked, series }); retranslateAll(); };
  $('close').onclick = () => { send('off', {}); stop(); };
  const toggleBar = () => { const b = root.querySelector('.bar'); const min = b.classList.toggle('min'); $('logo').setAttribute('aria-expanded', String(!min)); };
  $('logo').onclick = toggleBar;
  $('logo').onkeydown = (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); toggleBar(); } };

  let relayout = 0;
  const onResize = () => { cancelAnimationFrame(relayout); relayout = requestAnimationFrame(() => { for (const [img, st] of imgs) if (st.layer) position(img, st); }); };
  // ménage : une image retirée ou remplacée (chapitre suivant, lecteur qui recycle ses images)
  // emporte sa traduction ; un changement d'adresse de la page repart de zéro
  // adresse de la page, sans la fin « #… » que beaucoup de lecteurs réécrivent en continu pendant
  // le défilement (atsu.moe : #rs=f:0.97…) ; gardée seulement si elle sert d'adresse (#/chapitre-12)
  const pageKey = () => {
    const h = location.hash;
    return location.origin + location.pathname + location.search + (/^#!?\//.test(h) ? h : '');
  };
  let lastHref = pageKey();
  const sweep = () => {
    if (pageKey() !== lastHref) {
      lastHref = pageKey();
      for (const st of imgs.values()) if (st.layer) st.layer.remove();
      imgs.clear();
      queue.length = 0;
      done = 0; failed = 0;
      scanSoon();
    }
    for (const [img, st] of [...imgs]) {
      const src = img.currentSrc || img.src;
      if (!img.isConnected || src !== st.src) {
        if (st.layer) st.layer.remove();
        imgs.delete(img);
        const qi = queue.indexOf(img);
        if (qi >= 0) queue.splice(qi, 1);
        if (img.isConnected) consider(img);
        continue;
      }
      if (st.layer) position(img, st);
      // filet de sécurité pendant le défilement : une page proche de l'écran ne reste jamais en attente
      if (st.state === 'queued' && !missing && !queue.includes(img) && near(img)) { queue.push(img); late = true; }
      // échec passager (réseau, service) : nouvel essai, deux fois au plus
      else if (st.state === 'error' && (st.errs || 0) < 3 && Date.now() - (st.errAt || 0) > 20000 && near(img)) {
        st.state = 'queued'; failed = Math.max(0, failed - 1); queue.push(img); late = true;
      }
    }
    if (late) {
      late = false;
      queue.sort((a, b) => (a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1));
      pump();
    }
    setStatus();
  };
  let late = false;
  // reprise de lecture : où en est ce chapitre (toutes les 5 s au plus, et seulement si ça a bougé)
  let progAt = 0, progF = -1;
  const progress = () => {
    if (!imgs.size || Date.now() - progAt < 5000) return;
    const se = document.scrollingElement || document.documentElement;
    const h = se.scrollHeight - innerHeight;
    if (h < innerHeight * 2) return; // pas une page de lecture
    const f = Math.max(0, Math.min(1, se.scrollTop / h));
    if (Math.abs(f - progF) < 0.01) return;
    progAt = Date.now();
    progF = f;
    send('progress', { series, url: location.href, title: document.title, frac: f });
  };
  const timer = setInterval(() => { sweep(); progress(); }, 700);

  function stop() {
    stopPage();
    clearInterval(timer);
    io.disconnect(); mo.disconnect();
    window.removeEventListener('resize', onResize);
    document.removeEventListener('load', onLoad, true);
    W.removeEventListener('message', onMsg);
    for (const st of imgs.values()) if (st.layer) st.layer.remove();
    imgs.clear();
    host.remove(); css.remove();
    delete window.__rngScans;
  }

  window.addEventListener('resize', onResize);
  document.addEventListener('load', onLoad, true);
  mo.observe(document.documentElement, { childList: true, subtree: true, attributes: true, attributeFilter: ['src', 'srcset', 'data-src'] });
  window.__rngScans = {
    stop,
    refresh: () => { scan(); setStatus(); },
    // langue changée dans les Réglages de RustNgo
    setLang: (code, choice, info) => {
      try { if (typeof choice === 'string') $('to').value = choice; } catch (e) {}
      try { targetNote(info); } catch (e) {}
      if (code && (code !== LANG || (info && info.redo))) applyLang(code);
    },
  };
  scan();
  setStatus();
})();
