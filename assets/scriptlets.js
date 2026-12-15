/// rng-helpers.fn
// JSON.parse et JSON.stringify d'origine : les scriptlets en remplacent plusieurs couches ; leur travail
// interne passe par ceux-ci, sinon chaque couche rappelle toutes les autres (une copie déclenchait
// des milliers d'appels et figeait YouTube)
const rngParse = JSON.parse;
const rngStringify = JSON.stringify;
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
// « clé, valeur, clé, valeur… » (arguments optionnels des scriptlets) → objet
function rngOpts(list) {
  const o = {};
  for (let i = 0; i + 1 < list.length; i += 2) o[list[i]] = list[i + 1];
  return o;
}
// expression : « /…/drapeaux » telle quelle, sinon texte exact (drapeaux par défaut pour le texte)
function rngRegex(s, flags) {
  const m = /^\/(.+)\/([dgimsuvy]*)$/s.exec(String(s));
  if (m) { try { return new RegExp(m[1], m[2]); } catch (e) { return null; } }
  return new RegExp(String(s).replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), flags || '');
}
// « propsToMatch » : adresse (« url:/re/ », « /re/ », texte) et méthode (« method:POST ») ; vide = tout
function rngRequestMatcher(props) {
  if (props === undefined || props === '') return () => true;
  const want = [];
  for (const part of String(props).split(/\s+/).filter(Boolean)) {
    const m = /^(\w+):(.*)$/.exec(part);
    const key = m && ['url', 'method'].includes(m[1]) ? m[1] : 'url';
    want.push({ key, p: rngPattern(m && key === m[1] ? m[2] : part) });
  }
  return (url, method) => want.every((w) => w.p.test(w.key === 'method' ? method : url));
}
// élagage de chemins « a.b.c » ; « [] » / « * » : toutes les clés ; « [-] » : retire les éléments du tableau
function rngPruner(prune, need) {
  const prunes = String(prune || '').split(/ +/).filter(Boolean);
  const needs = String(need || '').split(/ +/).filter(Boolean);
  const walk = (obj, segs, del) => {
    if (obj === null || typeof obj !== 'object') return false;
    const k = segs[0];
    const rest = segs.slice(1);
    if (k === '[-]' && Array.isArray(obj)) {
      let found = false;
      for (let i = obj.length - 1; i >= 0; i--) {
        if (rest.length === 0 || walk(obj[i], rest, false)) { found = true; if (del) obj.splice(i, 1); }
      }
      return found;
    }
    const keys = k === '[]' || k === '*' || k === '[-]' ? Object.keys(obj) : [k];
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
  return (o) => {
    if (o === null || typeof o !== 'object') return false;
    if (needs.length && !needs.every((p) => walk(o, p.split('.'), false))) return false;
    let changed = false;
    for (const p of prunes) if (walk(o, p.split('.'), true)) changed = true;
    return changed;
  };
}
// réponses de fetch : `edit(texte)` rend le nouveau texte (ou null pour ne rien changer)
function rngFetchEdit(match, edit) {
  window.fetch = new Proxy(window.fetch, {
    apply(t, self, args) {
      const p = Reflect.apply(t, self, args);
      let url = '';
      let method = 'GET';
      try {
        const a = args[0];
        url = a instanceof Request ? a.url : String(a);
        method = String((args[1] && args[1].method) || (a instanceof Request ? a.method : 'GET')).toUpperCase();
      } catch (e) {}
      if (!match(url, method)) return p;
      return p.then((r) => r.clone().text().then((text) => {
        const out = edit(text);
        if (out === null || out === undefined || out === text) return r;
        const nr = new Response(out, { status: r.status, statusText: r.statusText, headers: r.headers });
        try { Object.defineProperties(nr, { url: { value: r.url }, type: { value: r.type }, redirected: { value: r.redirected } }); } catch (e) {}
        return nr;
      }).catch(() => r));
    },
  });
}
// réponses de XMLHttpRequest : même principe, au moment où la page lit la réponse
function rngXhrEdit(match, edit) {
  const X = XMLHttpRequest.prototype;
  const info = new WeakMap();
  X.open = new Proxy(X.open, {
    apply(t, self, args) {
      info.set(self, { url: String(args[1] || ''), method: String(args[0] || 'GET').toUpperCase() });
      return Reflect.apply(t, self, args);
    },
  });
  for (const prop of ['response', 'responseText']) {
    const d = Object.getOwnPropertyDescriptor(X, prop);
    if (!d || !d.get) continue;
    Object.defineProperty(X, prop, {
      configurable: true,
      enumerable: d.enumerable,
      get: new Proxy(d.get, {
        apply(t, self, args) {
          const v = Reflect.apply(t, self, args);
          const i = info.get(self);
          if (!i || self.readyState !== 4 || !match(i.url, i.method)) return v;
          const type = self.responseType;
          if (type !== '' && type !== 'text' && type !== 'json') return v;
          if (i.out === undefined) {
            let text = '';
            try { text = type === 'json' ? rngStringify(v) : String(v); } catch (e) { return v; }
            const out = edit(text);
            i.out = out === null || out === undefined ? text : out;
            i.changed = i.out !== text;
          }
          if (!i.changed) return v;
          if (type === 'json' && prop === 'response') { try { return rngParse(i.out); } catch (e) { return v; } }
          return i.out;
        },
      }),
    });
  }
}
// JSONPath réduit des listes de uBlock Origin : « [?.a.b=="x"] », « [?.a*="x"] », « [?.a=/re/] », « [?.a] »,
// « .clé », « ..clé », « [*] », puis « +={…} » (fusion), « =valeur » ou « =repl({"regex","replacement"}) »
function rngJsonq(q) {
  q = String(q);
  let i = 0;
  const steps = [];
  let op = null;
  const readValue = (s) => {
    s = s.trim();
    if (s.startsWith('repl(') && s.endsWith(')')) {
      try {
        const r = rngParse(s.slice(5, -1));
        const src = String(r.regex).replace(/\u0008/g, '\\b');
        return { repl: rngRegex(/^\/.+\/[a-z]*$/s.test(src) ? src : '/' + src + '/'), with: String(r.replacement || '') };
      } catch (e) { return undefined; }
    }
    if (/^\/.+\/[a-z]*$/s.test(s)) return { re: rngRegex(s) };
    try { return { value: rngParse(s) }; } catch (e) { return { value: s }; }
  };
  while (i < q.length) {
    const rest = q.slice(i);
    if (rest.startsWith('+=')) { op = { merge: readValue(rest.slice(2)) }; break; }
    if (rest.startsWith('=')) { op = { set: readValue(rest.slice(1)) }; break; }
    if (rest.startsWith('[?')) {
      // fin du filtre : le « ] » qui n'est ni dans un texte entre guillemets ni dans une expression
      let j = i + 2;
      let inStr = false;
      let inRe = false;
      for (; j < q.length; j++) {
        const c = q[j];
        if (c === '\\') { j++; continue; }
        if (inStr) { if (c === '"') inStr = false; continue; }
        if (inRe) { if (c === '/') inRe = false; continue; }
        if (c === '"') inStr = true;
        else if (c === '/' && q[j - 1] === '=') inRe = true;
        else if (c === ']') break;
      }
      const body = q.slice(i + 2, j);
      // « .chemin » puis, s'il y en a un, l'opérateur et la valeur
      const m = /^\.?([^=!*^$\s]+)\s*(?:(==|!=|\*=|\^=|\$=|=)\s*([\s\S]*))?$/.exec(body);
      if (!m) return null;
      steps.push({ filter: { path: m[1].split('.').filter(Boolean), op: m[2] || '', v: m[2] ? readValue(m[3]) : null } });
      i = j + 1;
      continue;
    }
    if (rest.startsWith('[*]') || rest.startsWith('.*')) { steps.push({ all: true }); i += 3 - (rest.startsWith('.*') ? 1 : 0); continue; }
    if (rest.startsWith('[') && /^\[(-?\d+)\]/.test(rest)) { const n = /^\[(-?\d+)\]/.exec(rest); steps.push({ key: n[1] }); i += n[0].length; continue; }
    const deep = rest.startsWith('..');
    const m = /^\.{1,2}([^.[=+]+)/.exec(rest);
    if (!m) return null;
    steps.push(deep ? { deep: m[1] } : { key: m[1] });
    i += m[0].length;
  }
  const get = (o, path) => { for (const k of path) { if (o === null || typeof o !== 'object') return undefined; o = o[k]; } return o; };
  const test = (node, f) => {
    const v = get(node, f.path);
    if (!f.op) return v !== undefined;
    const w = f.v || {};
    if (f.op === '=' && w.re) return typeof v === 'string' && w.re.test(v);
    const x = w.value;
    switch (f.op) {
      case '==': case '=': return v === x;
      case '!=': return v !== x;
      case '*=': return typeof v === 'string' && v.includes(String(x));
      case '^=': return typeof v === 'string' && v.startsWith(String(x));
      case '$=': return typeof v === 'string' && v.endsWith(String(x));
    }
    return false;
  };
  return {
    // `dry` : dit seulement si la requête vise quelque chose (sans rien modifier)
    apply(root, dry) {
      // ensemble courant : [parent, clé, valeur]
      let cur = [[null, null, root]];
      for (const s of steps) {
        const next = [];
        for (const [, , v] of cur) {
          if (v === null || typeof v !== 'object') continue;
          if (s.filter) {
            if (Array.isArray(v)) v.forEach((e, k) => { if (e && typeof e === 'object' && test(e, s.filter)) next.push([v, k, e]); });
            else if (test(v, s.filter)) next.push([null, null, v]);
          } else if (s.all) {
            for (const k of Object.keys(v)) next.push([v, k, v[k]]);
          } else if (s.deep) {
            const seen = new Set();
            const visit = (o) => {
              if (o === null || typeof o !== 'object' || seen.has(o)) return;
              seen.add(o);
              if (Object.prototype.hasOwnProperty.call(o, s.deep)) next.push([o, s.deep, o[s.deep]]);
              for (const k of Object.keys(o)) visit(o[k]);
            };
            visit(v);
          } else {
            const k = Array.isArray(v) && /^-\d+$/.test(s.key) ? v.length + Number(s.key) : s.key;
            if (k in v || op) next.push([v, k, v[k]]);
          }
        }
        cur = next;
        if (!cur.length) return false;
      }
      if (!op) return false;
      if (dry) return true;
      let changed = false;
      for (const [parent, key, v] of cur) {
        if (op.merge) {
          const m = op.merge && op.merge.value;
          if (v && typeof v === 'object' && m && typeof m === 'object') { Object.assign(v, m); changed = true; }
        } else if (op.set && parent) {
          const w = op.set;
          if (w.repl) {
            if (typeof v === 'string') { const out = v.replace(w.repl, w.with); if (out !== v) { parent[key] = out; changed = true; } }
          } else if ('value' in w) { parent[key] = w.value; changed = true; }
        }
      }
      return changed;
    },
  };
}
// fonction désignée par « a.b.c » : [objet qui la porte, nom]
function rngOwner(chain) {
  const parts = String(chain).split('.');
  let owner = window;
  for (let i = 0; i < parts.length - 1; i++) {
    owner = owner[parts[i]];
    if (owner === null || owner === undefined) return null;
  }
  const name = parts[parts.length - 1];
  return typeof owner[name] === 'function' ? [owner, name] : null;
}
// texte d'un script inséré dans la page (les pages à « Trusted Types » refusent le texte brut)
function rngScriptText(node, text) {
  try {
    if (window.trustedTypes && window.trustedTypes.createPolicy) {
      if (!rngScriptText.policy) rngScriptText.policy = window.trustedTypes.createPolicy('rngs-' + Math.random().toString(36).slice(2, 8), { createScript: (s) => s });
      node.text = rngScriptText.policy.createScript(text);
      return;
    }
  } catch (e) {}
  try { node.textContent = text; } catch (e) {}
}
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
  const prune1 = rngPruner(prune, need);
  const apply = (o) => { try { prune1(o); } catch (e) {} return o; };
  JSON.parse = new Proxy(JSON.parse, { apply(t, self, args) { return apply(Reflect.apply(t, self, args)); } });
  Response.prototype.json = new Proxy(Response.prototype.json, {
    apply(t, self, args) { return Reflect.apply(t, self, args).then(apply); },
  });
}

/// json-prune-fetch-response.js jpfr.js
function jsonPruneFetchResponse(prune = '', need = '', ...extra) {
  if (prune === '') return;
  const o = rngOpts(extra);
  const prune1 = rngPruner(prune, need);
  rngFetchEdit(rngRequestMatcher(o.propsToMatch), (text) => {
    try { const j = rngParse(text); return prune1(j) ? rngStringify(j) : null; } catch (e) { return null; }
  });
}

/// json-prune-xhr-response.js jpxr.js
function jsonPruneXhrResponse(prune = '', need = '', ...extra) {
  if (prune === '') return;
  const o = rngOpts(extra);
  const prune1 = rngPruner(prune, need);
  rngXhrEdit(rngRequestMatcher(o.propsToMatch), (text) => {
    try { const j = rngParse(text); return prune1(j) ? rngStringify(j) : null; } catch (e) { return null; }
  });
}

/// trusted-replace-fetch-response.js trusted-rpfr.js
function replaceFetchResponse(pattern = '', replacement = '', props = '') {
  if (pattern === '') return;
  const re = pattern === '*' ? /^[\s\S]*$/ : rngRegex(pattern, 'gms');
  if (!re) return;
  rngFetchEdit(rngRequestMatcher(props), (text) => text.replace(re, replacement));
}

/// trusted-replace-xhr-response.js trusted-rpxr.js
function replaceXhrResponse(pattern = '', replacement = '', props = '') {
  if (pattern === '') return;
  const re = pattern === '*' ? /^[\s\S]*$/ : rngRegex(pattern, 'gms');
  if (!re) return;
  rngXhrEdit(rngRequestMatcher(props), (text) => text.replace(re, replacement));
}

/// trusted-replace-node-text.js trusted-rpnt.js replace-node-text.js rpnt.js
function replaceNodeText(nodeName = '', pattern = '', replacement = '', ...extra) {
  if (nodeName === '' || pattern === '') return;
  const o = rngOpts(extra);
  const tag = nodeName.toUpperCase();
  const re = rngRegex(pattern, 'gms');
  if (!re) return;
  const cond = o.condition ? rngPattern(o.condition) : null;
  const skip = o.excludes ? rngPattern(o.excludes) : null;
  const max = parseInt(o.sedCount, 10) || 0;
  let count = 0;
  let obs = null;
  const handle = (node) => {
    if (!node || node.nodeName !== tag) return;
    const text = node.textContent;
    if (!text || (cond && !cond.test(text)) || (skip && skip.test(text))) return;
    const out = text.replace(re, replacement);
    if (out === text) return;
    if (tag === 'SCRIPT') rngScriptText(node, out); else node.textContent = out;
    count += 1;
    if (max && count >= max && obs) obs.disconnect();
  };
  obs = new MutationObserver((mutations) => {
    for (const m of mutations) {
      for (const n of m.addedNodes) {
        if (n.nodeType === 3) handle(n.parentNode); else handle(n);
      }
    }
  });
  obs.observe(document, { childList: true, subtree: true });
  // comme uBlock : surveillance arrêtée quand le document est prêt, sauf « stay » ou « quitAfter »
  if (o.stay) return;
  const quit = () => {
    const after = parseInt(o.quitAfter, 10) || 0;
    if (after > 0) setTimeout(() => obs.disconnect(), after); else obs.disconnect();
  };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', quit, { once: true }); else quit();
}

/// trusted-edit-inbound-object.js
function editInboundObject(chain = '', argPos = '', jsonq = '') {
  if (chain === '' || jsonq === '') return;
  const at = rngOwner(chain);
  const q = rngJsonq(jsonq);
  if (!at || !q) return;
  const pos = parseInt(argPos, 10) || 0;
  let busy = false;
  at[0][at[1]] = new Proxy(at[0][at[1]], {
    apply(t, self, args) {
      const a = args[pos];
      if (!busy && a !== null && typeof a === 'object') {
        busy = true;
        // copie seulement si la requête vise l'objet : la plupart des appels ne sont pas concernés
        try {
          if (q.apply(a, true)) {
            const copy = rngParse(rngStringify(a));
            if (q.apply(copy)) { args = Array.from(args); args[pos] = copy; }
          }
        } catch (e) {}
        busy = false;
      }
      return Reflect.apply(t, self, args);
    },
  });
}

/// trusted-prevent-dom-bypass.js
function preventDomBypass(chain = '', prop = '') {
  if (chain === '') return;
  const at = rngOwner(chain);
  if (!at) return;
  // une page qui récupère une fonction neuve dans une iframe vide reçoit celle de la page
  // (comme uBlock : seulement l'élément ajouté, et seulement une iframe vide ou du même document)
  at[0][at[1]] = new Proxy(at[0][at[1]], {
    apply(t, self, args) {
      const r = Reflect.apply(t, self, args);
      for (const n of args) {
        if (!(n instanceof HTMLIFrameElement)) continue;
        try {
          const w = n.contentWindow;
          if (!w) continue;
          const href = w.location.href;
          if (href !== 'about:blank' && href !== location.href) continue;
          if (prop) {
            const path = prop.split('.');
            let mine = window;
            let theirs = w;
            for (const k of path.slice(0, -1)) { mine = mine[k]; theirs = theirs[k]; }
            theirs[path[path.length - 1]] = mine[path[path.length - 1]];
          } else {
            Object.defineProperty(n, 'contentWindow', { value: window });
          }
        } catch (e) {}
      }
      return r;
    },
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
    if (!node || node.nodeName !== tag || !p.test(node.textContent)) return;
    if (tag === 'SCRIPT') rngScriptText(node, ''); else node.textContent = '';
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
