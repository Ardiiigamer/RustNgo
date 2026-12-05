// RustNgo - anti pop-up / anti clic détourné (s'exécute aussi dans les lecteurs vidéo en iframe)
(() => {
  if (window.__rngPopup) return;
  window.__rngPopup = true;
  const site = (h) => {
    const p = String(h || '').toLowerCase().replace(/^www\./, '').split('.');
    const n = p.length > 2 && /^(co|com|org|net|gouv|ac|gv)$/.test(p[p.length - 2]) ? 3 : 2;
    return p.slice(-n).join('.');
  };
  const here = site(location.hostname);
  let top = '';
  try { top = site(window.top.location.hostname); } catch (e) {
    try { const a = location.ancestorOrigins; if (a && a.length) top = site(new URL(a[a.length - 1]).hostname); } catch (e2) {}
  }
  const abs = (u) => { try { return new URL(u, location.href); } catch (e) { return null; } };
  const foreign = (u) => {
    const x = abs(u);
    if (!x || !/^https?:$/.test(x.protocol)) return false;
    const s = site(x.hostname);
    return s !== here && s !== top;
  };
  const vw = () => Math.max(1, innerWidth * innerHeight);
  const covers = (el) => {
    const r = el.getBoundingClientRect();
    return r.width * r.height > vw() * 0.3;
  };
  const overMedia = (el) => {
    const r = el.getBoundingClientRect();
    if (r.width < 20 || r.height < 20) return false;
    for (const m of document.querySelectorAll('video, iframe, canvas, object, embed')) {
      if (m === el || el.contains(m)) continue;
      const b = m.getBoundingClientRect();
      if (b.width > 120 && b.height > 80 && !(b.right < r.left || b.left > r.right || b.bottom < r.top || b.top > r.bottom)) return true;
    }
    return false;
  };
  const invisible = (el) => {
    const st = getComputedStyle(el);
    if (parseFloat(st.opacity) < 0.15 || st.visibility === 'hidden') return true;
    const txt = (el.innerText || '').trim();
    return txt === '' && !el.querySelector('img, svg, picture') && st.backgroundImage === 'none';
  };
  // Un « vrai » contrôle : bouton ou lien visible, de taille raisonnable.
  const realControl = (t) => {
    if (!t || !t.closest) return false;
    const c = t.closest('a[href], button, [role="button"], input[type="button"], input[type="submit"], [onclick]');
    if (!c || c === document.body || c === document.documentElement) return false;
    if (covers(c) || invisible(c)) return false;
    return true;
  };

  // Fenêtre factice rendue quand une ouverture est bloquée. Les scripts de pub des lecteurs
  // « ouvrent une fenêtre puis relancent le clic sur la vidéo » : avec null, ils plantent avant
  // de relancer le clic et la vidéo ne démarre jamais. Avec ce leurre, ils vont jusqu'au bout.
  const fakeWin = (() => {
    const noop = function () {};
    const loc = new Proxy({}, { get: (t, p) => (p === 'href' ? 'about:blank' : p === 'toString' ? () => 'about:blank' : noop), set: () => true });
    let doc = {};
    try { doc = document.implementation.createHTMLDocument(''); } catch (e) {}
    let fw = null;
    fw = new Proxy({}, {
      get(t, p) {
        if (p === 'closed') return false;
        if (p === 'location') return loc;
        if (p === 'document') return doc;
        if (p === 'window' || p === 'self' || p === 'top' || p === 'parent' || p === 'frames') return fw;
        if (p === 'opener') return window;
        if (p === 'name') return '';
        if (p === 'length') return 0;
        if (p === Symbol.toStringTag) return 'Window';
        if (p === 'then' || typeof p === 'symbol') return undefined;
        return noop;
      },
      set: () => true,
    });
    return fw;
  })();

  // Calque retiré : le clic est transmis à ce qu'il y a dessous (souvent le bouton « lecture »).
  const passThrough = (e, layer) => {
    try {
      layer.style.setProperty('pointer-events', 'none', 'important');
      const under = document.elementFromPoint(e.clientX, e.clientY);
      try { layer.remove(); } catch (x) {}
      if (under && under !== layer && !layer.contains(under) && e.type === 'click') {
        under.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, view: window, clientX: e.clientX, clientY: e.clientY, button: 0 }));
      }
    } catch (x) {}
  };

  // Bibliothèques de pub connues (Adcash…) : arrêtées dès qu'elles se cherchent elles-mêmes.
  const abortOn = (name, mode) => {
    try {
      let v;
      Object.defineProperty(window, name, {
        configurable: false,
        get() { if (mode === 'read') throw new ReferenceError(name); return v; },
        set(x) { if (mode === 'write') throw new ReferenceError(name); v = x; },
      });
    } catch (e) {}
  };
  abortOn('aclib', 'read');
  abortOn('AtcshAltNm', 'read');
  // Uqload : déclencheur de pop-under accroché au premier clic sur la vidéo
  if (/(^|\.)uqloads?\./i.test(location.hostname)) abortOn('onClickTrigger', 'write');

  let last = { t: 0, target: null };
  addEventListener('pointerdown', (e) => { last = { t: Date.now(), target: e.target }; }, true);

  // 1) Calques invisibles posés sur les lecteurs : le clic est neutralisé et le calque retiré.
  const trap = (e) => {
    const a = e.target && e.target.closest ? e.target.closest('a[href]') : null;
    if (!a || !foreign(a.href)) return;
    if (invisible(a) && (covers(a) || overMedia(a))) {
      e.preventDefault();
      e.stopImmediatePropagation();
      passThrough(e, a);
    }
  };
  addEventListener('click', trap, true);
  addEventListener('auxclick', trap, true);

  // Liens typiques des régies (onglets forcés) : « /4/<32 hex>?psid= », « /5/9009489 »…
  const AD = /^https?:\/\/[^/]+\/(?:4|5|7|10|14)\/(?:\d{6,9}|[0-9a-f]{32})(?:[/?#]|$)|[?&](?:psid|zoneid|zone_id)=|\/(?:afu|ntfc)\.php/i;
  const adLink = (u) => { const x = abs(u); return !!x && AD.test(x.href); };
  // Lecteur intégré (iframe d'un autre site) : il n'a aucune raison d'ouvrir un autre site.
  const inFrame = (() => { try { return window.top !== window.self; } catch (e) { return true; } })();
  const blocked = (url) => {
    const blank = url === '' || url === 'about:blank';
    if (adLink(url)) return true;
    if (inFrame && (blank || foreign(url))) return true;
    const recent = Date.now() - last.t < 1500;
    return (blank || foreign(url)) && !(recent && realControl(last.target));
  };

  // 2) window.open : seuls les clics sur un vrai contrôle de la page principale peuvent ouvrir un autre site.
  const guardOpen = (orig) => new Proxy(orig, {
    apply(target, self, args) {
      const url = args[0] === undefined ? '' : String(args[0]);
      if (blocked(url)) return fakeWin;
      return Reflect.apply(target, self, args);
    },
  });
  window.open = guardOpen(window.open);

  // 3) Liens « target=_blank » cliqués par script (ou dans un lecteur intégré) vers un autre site.
  const anchorBad = (a, scripted) => {
    if (!a || a.tagName !== 'A' || !a.href) return false;
    if (adLink(a.href)) return true;
    const t = (a.getAttribute('target') || '').toLowerCase();
    const newWin = t === '_blank' || t === '_new' || (t !== '' && t !== '_self' && t !== '_top' && t !== '_parent');
    if (!foreign(a.href)) return false;
    if (inFrame && (newWin || t === '_top')) return true;
    return scripted && newWin;
  };
  const origClick = HTMLElement.prototype.click;
  HTMLElement.prototype.click = function () {
    if (anchorBad(this, !(Date.now() - last.t < 1500 && realControl(last.target)))) return;
    return origClick.apply(this, arguments);
  };
  const origDispatch = EventTarget.prototype.dispatchEvent;
  EventTarget.prototype.dispatchEvent = function (ev) {
    try {
      if (ev && ev.type === 'click' && !ev.isTrusted && this instanceof HTMLAnchorElement && anchorBad(this, true)) return false;
    } catch (e) {}
    return origDispatch.apply(this, arguments);
  };
  const frameTrap = (e) => {
    const a = e.target && e.target.closest ? e.target.closest('a[href]') : null;
    if (a && (adLink(a.href) || (inFrame && anchorBad(a, false)))) {
      e.preventDefault();
      e.stopImmediatePropagation();
      // calque de pub posé sur le lecteur : on l'enlève et le clic va à la vidéo
      if (covers(a) || overMedia(a)) passThrough(e, a);
    }
  };
  addEventListener('click', frameTrap, true);
  addEventListener('auxclick', frameTrap, true);

  // 4) Contournement classique : window.open emprunté à une iframe vide créée par la page.
  try {
    const d = Object.getOwnPropertyDescriptor(HTMLIFrameElement.prototype, 'contentWindow');
    if (d && d.get) {
      Object.defineProperty(HTMLIFrameElement.prototype, 'contentWindow', {
        configurable: true,
        enumerable: d.enumerable,
        get() {
          const w = d.get.call(this);
          try { if (w && w.open && !w.__rngOpen) { w.open = guardOpen(w.open); w.__rngOpen = true; } } catch (e) {}
          return w;
        },
      });
    }
  } catch (e) {}
})();
