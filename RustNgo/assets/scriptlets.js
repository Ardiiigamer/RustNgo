/// rng-helpers.fn
function rngPattern(s) {
  if (s === undefined || s === null || s === '') return { test: () => true, any: true };
  s = String(s);
  let not = false;
  if (s.startsWith('!')) { not = true; s = s.slice(1); }
  let re = null;
  const m = /^\/(.+)\/([gimsu]*)$/.exec(s);
  if (m) { try { re = new RegExp(m[1], m[2].replace('g', '')); } catch (e) { re = null; } }
  if (re === null) re = new RegExp(s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
  return { test: (t) => re.test(String(t)) !== not, any: false };
}
function rngValue(v) {
  const table = {
    'undefined': undefined, 'false': false, 'true': true, 'null': null,
    "''": '', '""': '', 'emptyStr': '', '[]': [], 'emptyArr': [], '{}': {}, 'emptyObj': {},
    'noopFunc': function () {}, 'trueFunc': function () { return true; }, 'falseFunc': function () { return false; },
    'throwFunc': function () { throw new Error(''); }, 'noopCallbackFunc': function () { return function () {}; },
    'NaN': NaN, 'Infinity': Infinity, 'yes': 'yes', 'no': 'no', 'on': 'on', 'off': 'off',
  };
  if (Object.prototype.hasOwnProperty.call(table, v)) return { ok: true, value: table[v] };
  if (/^-?\d+(\.\d+)?$/.test(v) && Math.abs(Number(v)) <= 0x7FFF) return { ok: true, value: Number(v) };
  return { ok: false };
}
function rngTrapChain(root, chain, onLeaf) {
  const trap = (owner, path) => {
    const dot = path.indexOf('.');
    if (dot === -1) { onLeaf(owner, path); return; }
    const prop = path.slice(0, dot);
    const rest = path.slice(dot + 1);
    let v = owner[prop];
    if (v instanceof Object || (typeof v === 'object' && v !== null)) { trap(v, rest); return; }
    try {
      const d = Object.getOwnPropertyDescriptor(owner, prop);
      if (d && d.configurable === false) return;
      Object.defineProperty(owner, prop, {
        configurable: true,
        get() { return v; },
        set(a) { v = a; if (a instanceof Object) trap(a, rest); },
      });
    } catch (e) {}
  };
  trap(root, chain);
}
function rngSilence(id) {
  const prev = window.onerror;
  window.onerror = function (msg, ...rest) {
    if (typeof msg === 'string' && msg.includes(id)) return true;
    return prev instanceof Function ? prev.call(this, msg, ...rest) : false;
  };
}
function rngUid() { return 'rng' + Math.random().toString(36).slice(2); }
function rngFabStub() {
  const Fab = function () {};
  const p = Fab.prototype;
  p.check = function () {};
  p.clearEvent = function () {};
  p.emitEvent = function () {};
  p.on = function (detected, cb) { if (!detected && cb instanceof Function) cb(); return this; };
  p.onDetected = function () { return this; };
  p.onNotDetected = function (cb) { if (cb instanceof Function) cb(); return this; };
  p.setOption = function () {};
  const fab = new Fab();
  for (const n of ['FuckAdBlock', 'BlockAdBlock', 'SniffAdBlock']) {
    try { Object.defineProperty(window, n, { configurable: true, get() { return Fab; }, set() {} }); } catch (e) {}
  }
  for (const n of ['fuckAdBlock', 'blockAdBlock', 'sniffAdBlock']) {
    try { Object.defineProperty(window, n, { configurable: true, get() { return fab; }, set() {} }); } catch (e) {}
  }
}

/// set-constant.js set.js
function setConstant(chain = '', raw = '') {
  if (chain === '') return;
  const v = rngValue(raw);
  if (!v.ok) return;
  rngTrapChain(window, chain, (owner, prop) => {
    try {
      const d = Object.getOwnPropertyDescriptor(owner, prop);
      if (d && d.configurable === false) return;
      Object.defineProperty(owner, prop, { configurable: true, get() { return v.value; }, set() {} });
    } catch (e) {}
  });
}

/// abort-on-property-read.js aopr.js
function abortOnPropertyRead(chain = '') {
  if (chain === '') return;
  const id = rngUid();
  rngSilence(id);
  rngTrapChain(window, chain, (owner, prop) => {
    try { Object.defineProperty(owner, prop, { get() { throw new ReferenceError(id); }, set() {} }); } catch (e) {}
  });
}

/// abort-on-property-write.js aopw.js
function abortOnPropertyWrite(prop = '') {
  if (prop === '') return;
  const id = rngUid();
  rngSilence(id);
  rngTrapChain(window, prop, (owner, p) => {
    try { delete owner[p]; Object.defineProperty(owner, p, { set() { throw new ReferenceError(id); } }); } catch (e) {}
  });
}

/// abort-current-script.js acs.js abort-current-inline-script.js acis.js
function abortCurrentScript(chain = '', needle = '') {
  if (chain === '') return;
  const pat = rngPattern(needle);
  const id = rngUid();
  const self = document.currentScript;
  rngSilence(id);
  const check = () => {
    const e = document.currentScript;
    if (!(e instanceof HTMLScriptElement) || e === self) return;
    if (pat.test((e.src || '') + '\n' + (e.textContent || ''))) throw new ReferenceError(id);
  };
  rngTrapChain(window, chain, (owner, prop) => {
    try {
      const d = Object.getOwnPropertyDescriptor(owner, prop);
      if (d && d.configurable === false) return;
      let value = owner[prop];
      Object.defineProperty(owner, prop, {
        configurable: true,
        get() { check(); return d && d.get ? d.get.call(this) : value; },
        set(a) { check(); if (d && d.set) d.set.call(this, a); else value = a; },
      });
    } catch (e) {}
  });
}

/// prevent-addEventListener.js addEventListener-defuser.js aeld.js
function preventAddEventListener(type = '', handler = '') {
  if (type === '' && handler === '') return;
  const t = rngPattern(type);
  const h = rngPattern(handler);
  EventTarget.prototype.addEventListener = new Proxy(EventTarget.prototype.addEventListener, {
    apply(target, self, args) {
      let s = '';
      try { s = args[1] instanceof Function ? args[1].toString() : String(args[1] && args[1].handleEvent); } catch (e) {}
      if (t.test(args[0]) && h.test(s)) return undefined;
      return Reflect.apply(target, self, args);
    },
  });
}

/// prevent-setTimeout.js no-setTimeout-if.js nostif.js setTimeout-defuser.js
function preventSetTimeout(needle = '', delay = '') {
  if (needle === '' && delay === '') return;
  const n = rngPattern(needle);
  let not = false;
  let d = null;
  if (delay !== '') {
    let s = String(delay);
    if (s.startsWith('!')) { not = true; s = s.slice(1); }
    d = parseInt(s, 10);
    if (isNaN(d)) d = null;
  }
  window.setTimeout = new Proxy(window.setTimeout, {
    apply(target, self, args) {
      let defuse = n.test(String(args[0]));
      if (d !== null) { const eq = (Number(args[1]) || 0) === d; defuse = defuse && (not ? !eq : eq); }
      if (defuse) args[0] = function () {};
      return Reflect.apply(target, self, args);
    },
  });
}

/// prevent-setInterval.js no-setInterval-if.js nosiif.js setInterval-defuser.js
function preventSetInterval(needle = '', delay = '') {
  if (needle === '' && delay === '') return;
  const n = rngPattern(needle);
  let not = false;
  let d = null;
  if (delay !== '') {
    let s = String(delay);
    if (s.startsWith('!')) { not = true; s = s.slice(1); }
    d = parseInt(s, 10);
    if (isNaN(d)) d = null;
  }
  window.setInterval = new Proxy(window.setInterval, {
    apply(target, self, args) {
      let defuse = n.test(String(args[0]));
      if (d !== null) { const eq = (Number(args[1]) || 0) === d; defuse = defuse && (not ? !eq : eq); }
      if (defuse) args[0] = function () {};
      return Reflect.apply(target, self, args);
    },
  });
}

/// adjust-setTimeout.js nano-setTimeout-booster.js nano-stb.js
function adjustSetTimeout(needle = '', delay = '1000', boost = '0.05') {
  const p = rngPattern(needle);
  let d = delay === '*' ? -1 : parseInt(delay, 10);
  if (isNaN(d)) d = 1000;
  let b = parseFloat(boost);
  if (isNaN(b) || !isFinite(b)) b = 0.05;
  b = Math.min(Math.max(b, 0.001), 50);
  window.setTimeout = new Proxy(window.setTimeout, {
    apply(target, self, args) {
      if ((d === -1 || Number(args[1]) === d) && p.test(String(args[0]))) args[1] = (Number(args[1]) || 0) * b;
      return Reflect.apply(target, self, args);
    },
  });
}

/// adjust-setInterval.js nano-setInterval-booster.js nano-sib.js
function adjustSetInterval(needle = '', delay = '1000', boost = '0.05') {
  const p = rngPattern(needle);
  let d = delay === '*' ? -1 : parseInt(delay, 10);
  if (isNaN(d)) d = 1000;
  let b = parseFloat(boost);
  if (isNaN(b) || !isFinite(b)) b = 0.05;
  b = Math.min(Math.max(b, 0.001), 50);
  window.setInterval = new Proxy(window.setInterval, {
    apply(target, self, args) {
      if ((d === -1 || Number(args[1]) === d) && p.test(String(args[0]))) args[1] = (Number(args[1]) || 0) * b;
      return Reflect.apply(target, self, args);
    },
  });
}

/// json-prune.js
function jsonPrune(prune = '', need = '') {
  if (prune === '') return;
  const prunes = prune.split(/ +/).filter(Boolean);
  const needs = need === '' ? [] : need.split(/ +/).filter(Boolean);
  const walk = (obj, segs, del) => {
    if (obj === null || typeof obj !== 'object') return false;
    const k = segs[0];
    const rest = segs.slice(1);
    const keys = (k === '[]' || k === '*' || k === '[-]') ? Object.keys(obj) : [k];
    let found = false;
    for (const key of keys) {
      if (!(key in obj)) continue;
      if (rest.length === 0) {
        found = true;
        if (del) { try { delete obj[key]; } catch (e) {} }
      } else if (walk(obj[key], rest, del)) {
        found = true;
      }
    }
    return found;
  };
  const apply = (o) => {
    try {
      if (o === null || typeof o !== 'object') return o;
      if (needs.length && !needs.every((p) => walk(o, p.split('.'), false))) return o;
      for (const p of prunes) walk(o, p.split('.'), true);
    } catch (e) {}
    return o;
  };
  JSON.parse = new Proxy(JSON.parse, { apply(t, self, args) { return apply(Reflect.apply(t, self, args)); } });
  Response.prototype.json = new Proxy(Response.prototype.json, {
    apply(t, self, args) { return Reflect.apply(t, self, args).then(apply); },
  });
}

/// remove-attr.js ra.js
function removeAttr(attrs = '', selector = '') {
  if (attrs === '') return;
  const list = attrs.split(/\s*\|\s*/).filter(Boolean);
  const sel = selector || list.map((a) => '[' + CSS.escape(a) + ']').join(',');
  let pending = false;
  const run = () => {
    pending = false;
    try { for (const e of document.querySelectorAll(sel)) for (const a of list) e.removeAttribute(a); } catch (e) {}
  };
  const sched = () => { if (!pending) { pending = true; setTimeout(run, 50); } };
  const start = () => {
    run();
    try { new MutationObserver(sched).observe(document.documentElement, { attributes: true, attributeFilter: list, childList: true, subtree: true }); } catch (e) {}
  };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start, { once: true }); else start();
}

/// remove-class.js rc.js
function removeClass(classes = '', selector = '') {
  if (classes === '') return;
  const list = classes.split(/\s*\|\s*/).filter(Boolean);
  const sel = selector || list.map((c) => '.' + CSS.escape(c)).join(',');
  let pending = false;
  const run = () => {
    pending = false;
    try { for (const e of document.querySelectorAll(sel)) e.classList.remove(...list); } catch (e) {}
  };
  const sched = () => { if (!pending) { pending = true; setTimeout(run, 50); } };
  const start = () => {
    run();
    try { new MutationObserver(sched).observe(document.documentElement, { attributes: true, attributeFilter: ['class'], childList: true, subtree: true }); } catch (e) {}
  };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start, { once: true }); else start();
}

/// noeval-if.js prevent-eval-if.js
function noevalIf(needle = '') {
  const p = rngPattern(needle);
  window.eval = new Proxy(window.eval, {
    apply(t, self, args) { if (p.test(String(args[0]))) return undefined; return Reflect.apply(t, self, args); },
  });
}

/// noeval.js
function noeval() {
  window.eval = new Proxy(window.eval, { apply() { return undefined; } });
}

/// prevent-fetch.js no-fetch-if.js
function preventFetch(needle = '', body = '') {
  if (needle === '') return;
  const p = rngPattern(needle);
  window.fetch = new Proxy(window.fetch, {
    apply(t, self, args) {
      let url = '';
      try { url = args[0] instanceof Request ? args[0].url : String(args[0]); } catch (e) {}
      if (p.test(url)) {
        const b = body === 'emptyObj' ? '{}' : body === 'emptyArr' ? '[]' : '';
        return Promise.resolve(new Response(b, { status: 200, statusText: 'OK' }));
      }
      return Reflect.apply(t, self, args);
    },
  });
}

/// prevent-xhr.js no-xhr-if.js
function preventXhr(needle = '') {
  if (needle === '') return;
  const p = rngPattern(needle);
  const X = XMLHttpRequest.prototype;
  const open = X.open;
  const send = X.send;
  const blocked = new WeakSet();
  X.open = function (method, url) {
    try { if (p.test(String(url))) blocked.add(this); else blocked.delete(this); } catch (e) {}
    return open.apply(this, arguments);
  };
  X.send = function () {
    if (!blocked.has(this)) return send.apply(this, arguments);
    const x = this;
    try {
      Object.defineProperties(x, {
        readyState: { value: 4, configurable: true },
        status: { value: 200, configurable: true },
        statusText: { value: 'OK', configurable: true },
        responseText: { value: '', configurable: true },
        response: { value: '', configurable: true },
      });
    } catch (e) {}
    setTimeout(() => {
      try {
        x.dispatchEvent(new Event('readystatechange'));
        x.dispatchEvent(new ProgressEvent('load'));
        x.dispatchEvent(new ProgressEvent('loadend'));
      } catch (e) {}
    }, 1);
  };
}

/// prevent-window-open.js window.open-defuser.js no-window-open-if.js nowoif.js
function preventWindowOpen(needle = '') {
  const p = rngPattern(needle);
  window.open = new Proxy(window.open, {
    apply(t, self, args) {
      if (p.test(String(args[0] || ''))) return null;
      return Reflect.apply(t, self, args);
    },
  });
}

/// set-local-storage-item.js
function setLocalStorageItem(key = '', value = '') {
  if (key === '') return;
  const map = { "''": '', 'emptyStr': '', '{}': '{}', 'emptyObj': '{}', '[]': '[]', 'emptyArr': '[]' };
  const ok = ['undefined', 'false', 'true', 'null', 'yes', 'no', 'on', 'off', 'accept', 'reject', 'accepted', 'rejected', 'ok', '$remove$'];
  if (!(value in map) && !ok.includes(value) && !/^\d+$/.test(value)) return;
  try {
    if (value === '$remove$') localStorage.removeItem(key);
    else localStorage.setItem(key, value in map ? map[value] : value);
  } catch (e) {}
}

/// set-cookie.js
function setCookie(name = '', value = '', path = '') {
  if (name === '') return;
  const ok = ['true', 'false', 'yes', 'no', 'y', 'n', 'ok', 'on', 'off', 'accept', 'reject', 'accepted', 'rejected', 'allow', 'deny', 'necessary', 'essential', 'hide', 'hidden', 'dismiss', 'dismissed', '0', '1', ''];
  if (!ok.includes(value) && !/^\d{1,9}$/.test(value)) return;
  const p = path === 'none' ? '' : '; path=' + (path || '/');
  try { document.cookie = encodeURIComponent(name) + '=' + encodeURIComponent(value) + p + '; SameSite=Lax'; } catch (e) {}
}

/// remove-node-text.js rmnt.js
function removeNodeText(nodeName = '', needle = '') {
  if (nodeName === '' || needle === '') return;
  const tag = nodeName.toUpperCase();
  const p = rngPattern(needle);
  const handle = (node) => {
    if (node && node.nodeName === tag && p.test(node.textContent)) node.textContent = '';
  };
  const obs = new MutationObserver((mutations) => {
    for (const m of mutations) {
      for (const n of m.addedNodes) {
        if (n.nodeType === 3) handle(n.parentNode); else handle(n);
      }
    }
  });
  obs.observe(document, { childList: true, subtree: true });
  window.addEventListener('load', () => obs.disconnect(), { once: true });
}

/// nofab.js fuckadblock.js-3.2.0
function nofab() { rngFabStub(); }

/// nobab.js bab-defuser.js nobab2.js
function nobab() { rngFabStub(); }
