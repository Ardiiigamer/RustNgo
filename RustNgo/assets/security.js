// RustNgo - contrôle de sécurité PASSIF de la page affichée.
// Ne fait aucune requête et ne teste rien sur le site : il lit seulement ce que la page montre déjà.
(() => {
  const R = { libs: [], errors: [], pwHttp: false, formHttp: false, mixedActive: 0, mixedPassive: 0, generator: '', cookies: [], dirListing: false, phpinfo: false, debug: '' };
  try {
    const add = (name, version, from) => {
      if (!version) return;
      // la version annoncée par la bibliothèque elle-même prime sur le nom du fichier
      if (from === 'fichier' && R.libs.some((l) => l.name === name)) return;
      const v = String(version).trim().replace(/^v/i, '');
      if (!/^\d+(\.\d+){0,3}/.test(v)) return;
      if (!R.libs.some((l) => l.name === name && l.version === v)) R.libs.push({ name, version: v.match(/^\d+(\.\d+){0,3}/)[0], from });
    };
    const w = window;
    // 1) Bibliothèques présentes dans la page (version déclarée par la bibliothèque elle-même)
    try { if (w.jQuery && w.jQuery.fn && w.jQuery.fn.jquery) add('jquery', w.jQuery.fn.jquery, 'page'); } catch (e) {}
    try { if (w.jQuery && w.jQuery.ui && w.jQuery.ui.version) add('jquery-ui', w.jQuery.ui.version, 'page'); } catch (e) {}
    try { if (w.angular && w.angular.version) add('angularjs', w.angular.version.full, 'page'); } catch (e) {}
    try { if (w._ && w._.VERSION && typeof w._.template === 'function') add(w._.chunk ? 'lodash' : 'underscore', w._.VERSION, 'page'); } catch (e) {}
    try { if (w.moment && w.moment.version) add('moment', w.moment.version, 'page'); } catch (e) {}
    try { if (w.Handlebars && w.Handlebars.VERSION) add('handlebars', w.Handlebars.VERSION, 'page'); } catch (e) {}
    try { if (w.DOMPurify && w.DOMPurify.version) add('dompurify', w.DOMPurify.version, 'page'); } catch (e) {}
    try { if (w.Vue && w.Vue.version) add('vue', w.Vue.version, 'page'); } catch (e) {}
    try { if (w.ko && w.ko.version) add('knockout', w.ko.version, 'page'); } catch (e) {}
    try { if (w.Prototype && w.Prototype.Version) add('prototype', w.Prototype.Version, 'page'); } catch (e) {}
    try { if (w.CKEDITOR && w.CKEDITOR.version) add('ckeditor', w.CKEDITOR.version, 'page'); } catch (e) {}
    try { if (w.tinymce && w.tinymce.majorVersion) add('tinymce', w.tinymce.majorVersion + '.' + w.tinymce.minorVersion, 'page'); } catch (e) {}
    try {
      const b = w.bootstrap && (w.bootstrap.Tooltip || w.bootstrap.Modal);
      if (b && b.VERSION) add('bootstrap', b.VERSION, 'page');
      else if (w.jQuery && w.jQuery.fn && w.jQuery.fn.tooltip && w.jQuery.fn.tooltip.Constructor && w.jQuery.fn.tooltip.Constructor.VERSION) add('bootstrap', w.jQuery.fn.tooltip.Constructor.VERSION, 'page');
    } catch (e) {}
    // … et d'après le nom des fichiers chargés (« jquery-1.12.4.min.js », « jquery.min.js?ver=1.12.4 », « /jquery/3.4.1/ »)
    const NAMES = ['jquery-ui', 'jquery', 'bootstrap', 'angular', 'lodash', 'underscore', 'moment', 'handlebars', 'dompurify', 'vue', 'knockout', 'prototype'];
    for (const s of document.querySelectorAll('script[src]')) {
      const src = s.src.toLowerCase();
      for (const n of NAMES) {
        const k = n.replace(/[-.]/g, '[-._]?');
        const m = src.match(new RegExp('/' + k + '(?:\\.js)?[-@/]v?(\\d+\\.\\d+(?:\\.\\d+)?)')) ||
          src.match(new RegExp('/' + k + '(?:\\.min)?\\.js\\?(?:ver|v|version)=(\\d+\\.\\d+(?:\\.\\d+)?)'));
        if (m) { add(n === 'angular' ? 'angularjs' : n, m[1], 'fichier'); break; }
      }
    }
    // 2) Messages d'erreur techniques affichés (base de données, PHP, mode débogage…)
    const text = (document.body ? document.body.innerText : '').slice(0, 200000);
    const ERR = [
      ['sql', 'MySQL', /You have an error in your SQL syntax|Warning: mysqli?_[a-z_]+\(|supplied argument is not a valid MySQL|MySQLSyntaxErrorException|mysql_fetch_(?:array|assoc|row)\(\)/i],
      ['sql', 'PostgreSQL', /pg_query\(\): Query failed|PostgreSQL query failed|PSQLException|ERROR:\s+syntax error at or near/i],
      ['sql', 'SQL Server', /Unclosed quotation mark after the character string|Microsoft OLE DB Provider for SQL Server|\[SQL Server\]|System\.Data\.SqlClient\.SqlException/i],
      ['sql', 'Oracle', /\bORA-\d{5}:/],
      ['sql', 'SQLite', /SQLite3::(?:query|exec)|sqlite3\.OperationalError|SQLITE_ERROR/i],
      ['sql', 'PDO', /SQLSTATE\[[0-9A-Z]{5}\]/],
      ['php', 'PHP', /(?:Fatal error|Parse error|Warning|Notice|Deprecated):\s.{0,200}? in \S+\.php on line \d+/i],
      ['trace', 'Pile d\'appels', /Traceback \(most recent call last\)|Stack trace:\s*#0 |at [\w.$]+\([\w]+\.java:\d+\)/],
      ['debug', 'Django', /You're seeing this error because you have\s+DEBUG = True/],
      ['debug', 'ASP.NET', /Server Error in '\/.*' Application|Runtime Error\s+Description: An application error occurred/],
      ['debug', 'Laravel', /Whoops! There was an error|Illuminate\\[A-Za-z\\]+Exception/],
      ['debug', 'Ruby on Rails', /Action Controller: Exception caught/],
    ];
    for (const [kind, label, re] of ERR) {
      const m = text.match(re);
      if (m) R.errors.push({ kind, label, sample: m[0].slice(0, 140) });
    }
    if (document.getElementById('sf-toolbar') || document.querySelector('.sf-toolbar')) R.debug = 'Symfony (barre de débogage)';
    R.phpinfo = /PHP Version \d/.test(text) && /phpinfo\(\)|PHP Credits|Configuration File \(php\.ini\) Path/.test(text);
    R.dirListing = /^Index of \//.test(document.title) && /Parent Directory|\.\.\//.test(text);
    // 3) Mots de passe et formulaires envoyés sans chiffrement
    const https = location.protocol === 'https:';
    const pw = document.querySelector('input[type="password"]');
    if (pw && !https && location.protocol === 'http:' && !/^(localhost|127\.|192\.168\.|10\.|\[::1\])/.test(location.hostname)) R.pwHttp = true;
    for (const f of document.forms) {
      const a = (f.getAttribute('action') || '').trim();
      if (/^http:\/\//i.test(a) && f.querySelector('input[type="password"], input[name*="card" i], input[autocomplete^="cc-"]')) R.formHttp = true;
    }
    // 4) Contenu non chiffré dans une page chiffrée
    if (https) {
      for (const el of document.querySelectorAll('script[src^="http:"], iframe[src^="http:"], link[rel="stylesheet"][href^="http:"]')) R.mixedActive++;
      for (const el of document.querySelectorAll('img[src^="http:"], video[src^="http:"], audio[src^="http:"]')) R.mixedPassive++;
    }
    // 5) CMS déclaré (balise « generator »)
    const g = document.querySelector('meta[name="generator" i]');
    if (g) R.generator = (g.getAttribute('content') || '').slice(0, 80);
    // 6) Cookies de session lisibles par les scripts (sans « HttpOnly » : volables via une faille XSS)
    for (const c of document.cookie.split(';')) {
      const n = c.split('=')[0].trim();
      if (/^(PHPSESSID|JSESSIONID|ASP\.NET_SessionId|ASPSESSIONID\w*|laravel_session|ci_session|sessionid|connect\.sid|CFID|CFTOKEN|_session_id)$/i.test(n)) R.cookies.push(n);
    }
  } catch (e) {}
  return JSON.stringify(R);
})()
