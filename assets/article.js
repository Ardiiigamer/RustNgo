// RustNgo : mode lecture des articles et lecture à voix haute.
// Injecté seulement à la demande (bouton livre, F9, Ctrl+Maj+U). Le texte de l'article est extrait
// par Readability (Mozilla) d'une copie de la page, puis affiché par-dessus, dans un calque isolé.
// La voix est celle de Windows (synthèse vocale du système), rien ne sort du PC.
(() => {
  'use strict';
  const CFG = __ARTCFG__;
  const N = CFG.n;
  const wv = window.chrome && window.chrome.webview;
  const post = (op, o) => { try { wv && wv.postMessage(JSON.stringify(Object.assign({ rng: 'page', n: N, op }, o || {}))); } catch (e) {} };
  if (window.__rngArticle) return window.__rngArticle.run(CFG);

  // __READABILITY__

  let host = null, root = null, prefs = Object.assign({ size: 20, font: 'serif', theme: 'auto', width: 720, rate: 1 }, CFG.prefs || {});
  let bodyOverflow = '';
  const lang = (document.documentElement.lang || 'fr').toLowerCase();

  const CSS = `
:host{all:initial}
.rd{position:fixed;inset:0;overflow:auto;z-index:2147483647;--bg:#fbfaf7;--fg:#1d1f23;--mu:#6b7280;--ac:#2563eb;--bd:#e6e2d8;background:var(--bg);color:var(--fg);font-family:Georgia,"Iowan Old Style","Palatino Linotype",serif}
.rd.sans{font-family:"Segoe UI Variable Text","Segoe UI",system-ui,sans-serif}
.rd.sepia{--bg:#f4ecd8;--fg:#3b2f20;--mu:#7a6a55;--bd:#e3d6b8;--ac:#9a5b13}
.rd.dark{--bg:#17181b;--fg:#d9dade;--mu:#8b9099;--bd:#2c2f35;--ac:#7aa7ff}
.bar{position:sticky;top:0;display:flex;align-items:center;gap:6px;flex-wrap:wrap;padding:8px 14px;background:var(--bg);border-bottom:1px solid var(--bd);font:13px "Segoe UI",system-ui,sans-serif;z-index:2}
.bar .site{flex:1;color:var(--mu);white-space:nowrap;overflow:hidden;text-overflow:ellipsis;min-width:80px}
.bar button{font:inherit;color:var(--fg);background:transparent;border:1px solid var(--bd);border-radius:8px;height:30px;padding:0 10px;cursor:pointer}
.bar button:hover{border-color:var(--ac)}
.bar button.on{background:var(--ac);border-color:var(--ac);color:#fff}
.bar .grp{display:flex;gap:2px}
.bar .grp button{border-radius:0}.bar .grp button:first-child{border-radius:8px 0 0 8px}.bar .grp button:last-child{border-radius:0 8px 8px 0}
.bar select{font:inherit;color:var(--fg);background:var(--bg);border:1px solid var(--bd);border-radius:8px;height:30px}
article{max-width:var(--w);margin:0 auto;padding:36px 22px 120px;font-size:var(--s);line-height:1.65}
.meta{color:var(--mu);font:13px "Segoe UI",system-ui,sans-serif;margin-bottom:10px}
h1{font-size:1.7em;line-height:1.2;margin:.2em 0 .6em}
.content h2{font-size:1.3em;margin:1.4em 0 .5em}.content h3{font-size:1.12em;margin:1.2em 0 .4em}
.content p{margin:0 0 1em}
.content a{color:var(--ac)}
.content img,.content video,.content figure{max-width:100%;height:auto;border-radius:6px}
.content figure{margin:1.2em 0}.content figcaption{color:var(--mu);font-size:.85em}
.content blockquote{margin:1em 0;padding:.2em 1em;border-left:3px solid var(--bd);color:var(--mu)}
.content pre{overflow:auto;background:rgba(127,127,127,.12);padding:10px;border-radius:8px;font-size:.85em}
.content table{border-collapse:collapse;max-width:100%;display:block;overflow:auto}.content td,.content th{border:1px solid var(--bd);padding:4px 8px}
.speaking{background:rgba(250,204,21,.28);border-radius:4px;box-shadow:0 0 0 4px rgba(250,204,21,.28)}
.mini{position:fixed;right:18px;bottom:18px;display:flex;gap:6px;align-items:center;background:rgba(24,26,32,.94);color:#eee;border-radius:12px;padding:6px;font:13px "Segoe UI",system-ui,sans-serif;box-shadow:0 8px 24px rgba(0,0,0,.35);z-index:3}
.mini button{font:inherit;color:#eee;background:transparent;border:0;border-radius:8px;height:30px;padding:0 10px;cursor:pointer}.mini button:hover{background:#2c3039}
@media (prefers-reduced-motion: reduce){*{scroll-behavior:auto!important}}`;

  const themeClass = () => {
    const t = prefs.theme === 'auto' ? (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light') : prefs.theme;
    return t + (prefs.font === 'sans' ? ' sans' : '');
  };
  const savePrefs = () => post('readerPrefs', { prefs });
  const applyPrefs = () => {
    if (!root) return;
    const rd = root.querySelector('.rd');
    rd.className = 'rd ' + themeClass();
    rd.style.setProperty('--s', prefs.size + 'px');
    rd.style.setProperty('--w', prefs.width + 'px');
    for (const b of root.querySelectorAll('[data-theme]')) b.classList.toggle('on', b.dataset.theme === prefs.theme);
    for (const b of root.querySelectorAll('[data-font]')) b.classList.toggle('on', b.dataset.font === prefs.font);
  };

  function open() {
    if (host) return true;
    let r = null;
    try { r = new Readability(document.cloneNode(true), { charThreshold: 300 }).parse(); } catch (e) { r = null; }
    if (!r || !r.content || (r.textContent || '').trim().length < 300) return false;
    host = document.createElement('div');
    host.id = 'rng-article';
    host.style.cssText = 'all:initial;position:fixed;inset:0;z-index:2147483647';
    root = host.attachShadow({ mode: 'closed' });
    const minutes = Math.max(1, Math.round((r.textContent || '').split(/\s+/).length / 230));
    const site = r.siteName || location.hostname.replace(/^www\./, '');
    root.innerHTML = `<style>${CSS}</style><div class="rd"><div class="bar">
      <span class="site"></span>
      <div class="grp"><button data-size="-1" title="Texte plus petit">A−</button><button data-size="1" title="Texte plus grand">A+</button></div>
      <div class="grp"><button data-font="serif">Serif</button><button data-font="sans">Sans</button></div>
      <div class="grp"><button data-theme="light" title="Clair">Clair</button><button data-theme="sepia" title="Sépia">Sépia</button><button data-theme="dark" title="Sombre">Sombre</button><button data-theme="auto" title="Comme Windows">Auto</button></div>
      <div class="grp"><button data-width="-80" title="Colonne plus étroite">⟩⟨</button><button data-width="80" title="Colonne plus large">⟨⟩</button></div>
      <button id="say">▶ Écouter</button><button id="quit" title="Échap">Quitter</button></div>
      <article lang="${lang.replace(/[^a-z-]/g, '')}"><div class="meta"></div><h1></h1><div class="content"></div></article></div>`;
    root.querySelector('.site').textContent = site;
    root.querySelector('.meta').textContent = [r.byline, minutes + ' min de lecture'].filter(Boolean).join(' · ');
    root.querySelector('h1').textContent = r.title || document.title;
    root.querySelector('.content').innerHTML = r.content;
    // les liens de l'article s'ouvrent normalement ; les scripts éventuels ne s'exécutent pas (innerHTML)
    for (const b of root.querySelectorAll('[data-size]')) b.onclick = () => { prefs.size = Math.max(14, Math.min(32, prefs.size + 2 * +b.dataset.size)); applyPrefs(); savePrefs(); };
    for (const b of root.querySelectorAll('[data-font]')) b.onclick = () => { prefs.font = b.dataset.font; applyPrefs(); savePrefs(); };
    for (const b of root.querySelectorAll('[data-theme]')) b.onclick = () => { prefs.theme = b.dataset.theme; applyPrefs(); savePrefs(); };
    for (const b of root.querySelectorAll('[data-width]')) b.onclick = () => { prefs.width = Math.max(480, Math.min(1100, prefs.width + +b.dataset.width)); applyPrefs(); savePrefs(); };
    root.getElementById('quit').onclick = () => post('reader', { on: false });
    root.getElementById('say').onclick = () => (TTS ? (TTS.paused ? resume() : pause()) : speakArticle());
    bodyOverflow = document.documentElement.style.overflow;
    document.documentElement.style.setProperty('overflow', 'hidden', 'important');
    document.documentElement.appendChild(host);
    applyPrefs();
    root.querySelector('.rd').focus();
    return true;
  }

  function close() {
    stop();
    if (!host) return;
    host.remove();
    host = null;
    root = null;
    if (bodyOverflow) document.documentElement.style.overflow = bodyOverflow; else document.documentElement.style.removeProperty('overflow');
  }

  /* ---------- lecture à voix haute ---------- */
  let TTS = null, mini = null;
  const voiceFor = (l) => {
    const vs = speechSynthesis.getVoices();
    const base = (l || 'fr').slice(0, 2);
    return vs.find((v) => v.lang.toLowerCase().startsWith(base) && v.localService) || vs.find((v) => v.lang.toLowerCase().startsWith(base)) || null;
  };
  const sayBtn = () => { if (root) root.getElementById('say').textContent = !TTS ? '▶ Écouter' : TTS.paused ? '▶ Reprendre' : '❚❚ Pause'; if (mini) mini.querySelector('#mp').textContent = TTS && TTS.paused ? '▶ Reprendre' : '❚❚ Pause'; };
  function speakList(items, l) {
    stop();
    if (!('speechSynthesis' in window)) { post('speakFail', { why: 'nosynth' }); return; }
    TTS = { items, i: 0, paused: false, l };
    const go = () => {
      if (!TTS) return;
      if (TTS.i >= TTS.items.length) { stop(); return; }
      const it = TTS.items[TTS.i];
      if (TTS.mark) TTS.mark.classList.remove('speaking');
      if (it.el) { it.el.classList.add('speaking'); TTS.mark = it.el; it.el.scrollIntoView({ block: 'center', behavior: 'smooth' }); }
      const u = new SpeechSynthesisUtterance(it.text);
      u.lang = l.length === 2 ? (l === 'fr' ? 'fr-FR' : l) : l;
      const v = voiceFor(l);
      if (v) u.voice = v;
      u.rate = prefs.rate || 1;
      u.onend = () => { if (TTS && !TTS.stopped) { TTS.i++; go(); } };
      u.onerror = (e) => { if (TTS && e.error !== 'interrupted' && e.error !== 'canceled') { TTS.i++; go(); } };
      speechSynthesis.speak(u);
    };
    // les voix arrivent parfois juste après le premier appel
    if (!speechSynthesis.getVoices().length) { speechSynthesis.onvoiceschanged = () => { speechSynthesis.onvoiceschanged = null; go(); }; setTimeout(() => { if (TTS && TTS.i === 0 && !speechSynthesis.speaking) go(); }, 600); }
    else go();
    sayBtn();
  }
  function speakArticle() {
    if (!root) return;
    const els = [...root.querySelectorAll('h1, .content h2, .content h3, .content p, .content li, .content blockquote')].filter((e) => (e.innerText || '').trim().length > 1);
    speakList(els.map((el) => ({ el, text: el.innerText.trim() })), lang);
  }
  function speakSelection(text) {
    const parts = text.split(/(?<=[.!?…])\s+/).reduce((a, s) => { if (a.length && a[a.length - 1].length + s.length < 400) a[a.length - 1] += ' ' + s; else a.push(s); return a; }, []);
    mini = document.createElement('div');
    mini.style.cssText = 'all:initial;position:fixed;right:18px;bottom:18px;z-index:2147483647';
    const sh = mini.attachShadow({ mode: 'open' });
    sh.innerHTML = `<style>${CSS}</style><div class="mini"><span style="padding:0 6px">Lecture à voix haute</span><button id="mp">❚❚ Pause</button><button id="ms">Arrêter</button></div>`;
    sh.getElementById('mp').onclick = () => (TTS && TTS.paused ? resume() : pause());
    sh.getElementById('ms').onclick = () => stop();
    mini.querySelector = (s) => sh.querySelector(s);
    document.documentElement.appendChild(mini);
    speakList(parts.map((t) => ({ el: null, text: t })), lang);
  }
  function pause() { if (TTS) { speechSynthesis.pause(); TTS.paused = true; sayBtn(); } }
  function resume() { if (TTS) { speechSynthesis.resume(); TTS.paused = false; sayBtn(); } }
  function stop() {
    if (TTS) { TTS.stopped = true; if (TTS.mark) TTS.mark.classList.remove('speaking'); }
    TTS = null;
    try { speechSynthesis.cancel(); } catch (e) {}
    if (mini) { mini.remove(); mini = null; }
    sayBtn();
  }

  // run : « read » ouvre l'article ; « speak » lit la sélection, sinon ouvre l'article et le lit
  function run(cfg) {
    if (cfg && cfg.prefs) prefs = Object.assign(prefs, cfg.prefs);
    const mode = (cfg && cfg.mode) || 'read';
    if (mode === 'speak') {
      const sel = String(getSelection() || '').trim();
      if (sel.length > 1 && !host) { speakSelection(sel); return true; }
      if (!open()) return false;
      speakArticle();
      return true;
    }
    return open();
  }
  window.__rngArticle = { run, close, stop, isOpen: () => !!host };
  return run(CFG);
})()
