#!/usr/bin/env python3
"""Annonce automatique d'une nouvelle version de RustNgo.

Lancé par GitHub Actions une fois RustNgo.exe joint à la version publiée.

1. Lit le journal des versions (CHANGELOG.md) : les nouveautés depuis la dernière version publiée.
2. Écrit les textes d'annonce (Discord, Telegram, Bluesky, Mastodon, et à copier pour Reddit,
   X et l'onglet Communauté de YouTube) dans annonces.md et dans le résumé de l'exécution.
3. Publie sur chaque réseau dont les secrets sont configurés dans le dépôt ; les autres sont ignorés.
4. Joint annonces.md à la version GitHub : c'est le repère « déjà annoncée », qui évite d'annoncer
   deux fois la même version.

Uniquement la bibliothèque standard de Python : rien à installer.

Variables d'environnement (toutes facultatives sauf GITHUB_REPOSITORY) :
  TAG                    étiquette de la version (« v0.3.7 ») ; vide = dernière version publiée
  ESSAI=1                écrire les textes sans rien publier ni joindre
  FORCE=1                annoncer même si la version l'a déjà été, ou si c'est une version d'essai
  GITHUB_TOKEN           pour lire les versions et joindre annonces.md
  DISCORD_WEBHOOK_URL
  TELEGRAM_BOT_TOKEN, TELEGRAM_CHAT_ID
  BLUESKY_HANDLE, BLUESKY_APP_PASSWORD (BLUESKY_SERVICE, par défaut https://bsky.social)
  MASTODON_INSTANCE, MASTODON_TOKEN
"""

import datetime
import json
import os
import re
import sys
import urllib.error
import urllib.parse
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
ACCENT = 0x2B5FEB  # bleu de l'icône
MARKER = "annonces.md"


def env(name, default=""):
    return os.environ.get(name, default).strip()


# ------------------------------------------------------------------ journal des versions

def parse_version(s):
    # « v0.3.7 », mais aussi « RustNgo_v0.3.7 »
    m = re.search(r"(\d+)\.(\d+)\.(\d+)", s.strip())
    return tuple(int(x) for x in m.groups()) if m else None


def changelog_sections(text):
    """[(version, « 0.3.7 », date, titre, [points])], de la plus récente à la plus ancienne."""
    out = []
    cur = None
    for line in text.splitlines():
        m = re.match(r"^## (\d+\.\d+\.\d+) \(([^)]*)\)(?: : (.*))?$", line)
        if m:
            cur = (parse_version(m.group(1)), m.group(1), m.group(2), (m.group(3) or "").strip(), [])
            out.append(cur)
        elif cur and line.startswith("- "):
            cur[4].append(line[2:].strip())
        elif cur and line.startswith("  ") and cur[4]:
            cur[4][-1] += " " + line.strip()
    return out


def covered(sections, current, previous):
    """Versions à annoncer : celles publiées depuis la précédente (sinon toute la série 0.x)."""
    if previous:
        keep = [s for s in sections if previous < s[0] <= current]
    else:
        keep = [s for s in sections if s[0][:2] == current[:2] and s[0] <= current]
    return keep or [s for s in sections if s[0] == current]


# ------------------------------------------------------------------ textes

def cut(text, n):
    """Coupe proprement à n caractères (sur un mot, avec « … »)."""
    text = " ".join(text.split())
    if len(text) <= n:
        return text
    t = text[: n - 1]
    if " " in t[n // 2:]:
        t = t[: t.rfind(" ")]
    return t.rstrip(" ,;:.-") + "…"


def plain(text):
    """Sans la mise en forme Markdown du journal (gras, liens)."""
    text = re.sub(r"\*\*(.+?)\*\*", r"\1", text)
    text = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", text)
    return text.replace("`", "")


class Release:
    def __init__(self, tag, url, secs, repo):
        self.tag = tag
        self.version = ".".join(map(str, parse_version(tag)))
        self.url = url
        self.secs = secs
        self.repo = repo
        self.many = len(secs) > 1
        self.title = secs[0][3] if not self.many else "grosse mise à jour"
        self.icon = f"https://raw.githubusercontent.com/{repo}/main/docs/icon-256.png"

    def headline(self):
        return f"RustNgo {self.version} est disponible : {self.title[:1].lower() + self.title[1:]}" if self.title else f"RustNgo {self.version} est disponible"

    def points(self, per=220, limit=12):
        """Liste des nouveautés : titres des versions (mise à jour groupée) ou points de la version."""
        if self.many:
            # mise à jour groupée : le titre de chaque version, sans numéro ; les versions « Corrections » à la fin
            fixes = [s for s in self.secs if not s[3] or s[3].lower().startswith("correction")]
            pts = [plain(s[3]) for s in self.secs if s not in fixes]
            if fixes:
                pts.append("et des corrections")
                limit += 1
        else:
            pts = [plain(p) for p in self.secs[0][4]]
        more = len(pts) - limit
        pts = [cut(p, per) for p in pts[:limit]]
        if more > 0:
            pts.append(f"et {more} autre{'s' if more > 1 else ''} nouveauté{'s' if more > 1 else ''}")
        return pts


INTRO = "Navigateur gratuit et open source pour Windows : bloqueur de pubs, traduction des scans et des sous-titres en français, nettoyage du PC."


def text_discord(r):
    desc = "\n".join(f"• {p}" for p in r.points(per=300, limit=15))
    desc += f"\n\nMise à jour automatique depuis RustNgo, ou téléchargement sur GitHub."
    return {
        "username": "RustNgo",
        "avatar_url": r.icon,
        "allowed_mentions": {"parse": []},
        "embeds": [{
            "title": cut(r.headline(), 250),
            "url": r.url,
            "description": desc[:4000],
            "color": ACCENT,
            "thumbnail": {"url": r.icon},
            "footer": {"text": "RustNgo, le navigateur léger qui fait le ménage"},
        }],
    }


def html_escape(s):
    return s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


def text_telegram(r):
    pts = "\n".join(f"• {html_escape(p)}" for p in r.points(per=300, limit=15))
    return f"<b>{html_escape(r.headline())}</b>\n\n{pts}\n\n<a href=\"{html_escape(r.url)}\">Nouveautés et téléchargement</a>"


def text_mastodon(r, limit=500):
    tags = "#RustNgo #OpenSource #Windows #Navigateur"
    head = r.headline() + "."
    # les liens comptent 23 caractères sur Mastodon
    room = limit - len(head) - len(tags) - 23 - 8
    body = ""
    for p in r.points(per=140, limit=6):
        line = f"\n• {p}"
        if len(body) + len(line) > room:
            break
        body += line
    return f"{head}\n{body}\n\n{r.url}\n\n{tags}".replace("\n\n\n", "\n\n")


def text_short(r, limit):
    """Bluesky (300) et X (280, liens comptés 23)."""
    head = r.headline() + "."
    tail = "\n\nNouveautés et téléchargement : "
    link_len = 23 if limit == 280 else len(r.url)
    room = limit - len(head) - len(tail) - link_len
    extra = ""
    for cand in (" " + INTRO, " Navigateur gratuit et open source pour Windows."):
        if len(cand) <= room:
            extra = cand
            break
    return f"{head}{extra}{tail}{r.url}"


def text_reddit(r):
    title = f"RustNgo {r.version} : {r.title}" if r.title else f"RustNgo {r.version}"
    body = (
        f"Je développe RustNgo, un navigateur gratuit et open source pour Windows écrit en Rust "
        f"(moteur Edge WebView2). {INTRO.split(' : ', 1)[1][:1].upper() + INTRO.split(' : ', 1)[1][1:]}\n\n"
        f"Nouveautés de la version {r.version} :\n\n"
        + "\n".join(f"- {p}" for p in r.points(per=400, limit=15))
        + f"\n\nTéléchargement et code source : {r.url}\n\nLes retours et les idées sont les bienvenus."
    )
    return title[:300], body


def text_youtube(r):
    return f"{r.headline()} 🚀\n\n" + "\n".join(f"• {p}" for p in r.points(per=160, limit=8)) + f"\n\nÀ télécharger ici : {r.url}"


def build_markdown(r, texts):
    rt, rb = texts["reddit"]
    parts = [
        f"# Annonces de RustNgo {r.version}",
        "",
        f"Version : {r.url}",
        "",
        "## Reddit (à publier à la main, en respectant les règles de chaque communauté)",
        "",
        f"**Titre :** {rt}",
        "",
        "```",
        rb,
        "```",
        "",
        "## X / Twitter",
        "",
        "```",
        texts["x"],
        "```",
        "",
        "## YouTube (onglet Communauté)",
        "",
        "```",
        texts["youtube"],
        "```",
        "",
        "## Bluesky",
        "",
        "```",
        texts["bluesky"],
        "```",
        "",
        "## Mastodon",
        "",
        "```",
        texts["mastodon"],
        "```",
        "",
        "## Telegram",
        "",
        "```",
        texts["telegram"],
        "```",
        "",
        "## Discord",
        "",
        "```json",
        json.dumps(texts["discord"], ensure_ascii=False, indent=2),
        "```",
        "",
    ]
    return "\n".join(parts)


# ------------------------------------------------------------------ HTTP

def http(method, url, data=None, headers=None, raw=None, timeout=30):
    h = {"User-Agent": "RustNgo-annonce"}
    h.update(headers or {})
    body = None
    if raw is not None:
        body = raw
    elif data is not None:
        body = json.dumps(data, ensure_ascii=False).encode("utf-8")
        h.setdefault("Content-Type", "application/json; charset=utf-8")
    req = urllib.request.Request(url, data=body, headers=h, method=method)
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            txt = resp.read().decode("utf-8", "replace")
            return resp.status, (json.loads(txt) if txt.strip().startswith(("{", "[")) else txt)
    except urllib.error.HTTPError as e:
        txt = e.read().decode("utf-8", "replace")
        return e.code, txt[:500]


def gh(path, token, method="GET", data=None):
    api = env("GITHUB_API_URL", "https://api.github.com")
    h = {"Accept": "application/vnd.github+json"}
    if token:
        h["Authorization"] = f"Bearer {token}"
    return http(method, api + path, data=data, headers=h)


# ------------------------------------------------------------------ réseaux

def post_discord(r, payload):
    url = env("DISCORD_WEBHOOK_URL")
    if not url:
        return None
    sep = "&" if "?" in url else "?"
    code, resp = http("POST", url + sep + "wait=true", data=payload)
    return code in (200, 204), f"HTTP {code}"


def post_telegram(r, text):
    token, chat = env("TELEGRAM_BOT_TOKEN"), env("TELEGRAM_CHAT_ID")
    if not (token and chat):
        return None
    api = env("TELEGRAM_API", "https://api.telegram.org")
    code, resp = http("POST", f"{api}/bot{token}/sendMessage", data={
        "chat_id": chat, "text": text, "parse_mode": "HTML",
    })
    ok = code == 200 and isinstance(resp, dict) and resp.get("ok")
    return bool(ok), f"HTTP {code}"


def bluesky_facets(text, url):
    """Lien cliquable : les positions sont comptées en octets UTF-8."""
    i = text.rfind(url)
    if i < 0:
        return []
    start = len(text[:i].encode("utf-8"))
    return [{
        "index": {"byteStart": start, "byteEnd": start + len(url.encode("utf-8"))},
        "features": [{"$type": "app.bsky.richtext.facet#link", "uri": url}],
    }]


def post_bluesky(r, text):
    handle, pw = env("BLUESKY_HANDLE"), env("BLUESKY_APP_PASSWORD")
    if not (handle and pw):
        return None
    svc = env("BLUESKY_SERVICE", "https://bsky.social").rstrip("/")
    code, s = http("POST", f"{svc}/xrpc/com.atproto.server.createSession", data={"identifier": handle, "password": pw})
    if code != 200 or not isinstance(s, dict):
        return False, f"connexion refusée (HTTP {code})"
    auth = {"Authorization": f"Bearer {s['accessJwt']}"}
    record = {
        "$type": "app.bsky.feed.post",
        "text": text,
        "createdAt": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.000Z"),
        "langs": ["fr"],
        "facets": bluesky_facets(text, r.url),
    }
    # carte d'aperçu avec l'image du dépôt (facultative)
    img = os.path.join(ROOT, "docs", "apercu-github.png")
    if os.path.exists(img) and os.path.getsize(img) < 950_000:
        with open(img, "rb") as f:
            c2, b = http("POST", f"{svc}/xrpc/com.atproto.repo.uploadBlob", raw=f.read(),
                         headers=dict(auth, **{"Content-Type": "image/png"}))
        if c2 == 200 and isinstance(b, dict) and "blob" in b:
            record["embed"] = {"$type": "app.bsky.embed.external", "external": {
                "uri": r.url, "title": cut(r.headline(), 120), "description": INTRO, "thumb": b["blob"]}}
    code, resp = http("POST", f"{svc}/xrpc/com.atproto.repo.createRecord", headers=auth, data={
        "repo": s["did"], "collection": "app.bsky.feed.post", "record": record,
    })
    return code == 200, f"HTTP {code}"


def post_mastodon(r, text):
    inst, token = env("MASTODON_INSTANCE"), env("MASTODON_TOKEN")
    if not (inst and token):
        return None
    if not inst.startswith(("https://", "http://")):
        inst = "https://" + inst
    body = urllib.parse.urlencode({"status": text, "language": "fr", "visibility": "public"}).encode()
    code, resp = http("POST", inst.rstrip("/") + "/api/v1/statuses", raw=body, headers={
        "Authorization": f"Bearer {token}",
        "Content-Type": "application/x-www-form-urlencoded",
        "Idempotency-Key": f"rustngo-{r.tag}",
    })
    return code == 200, f"HTTP {code}"


# ------------------------------------------------------------------ principal

def summary(md):
    path = env("GITHUB_STEP_SUMMARY")
    if path:
        with open(path, "a", encoding="utf-8") as f:
            f.write(md + "\n")


def main():
    repo = env("GITHUB_REPOSITORY")
    token = env("GITHUB_TOKEN")
    essai = env("ESSAI") in ("1", "true", "oui")
    force = env("FORCE") in ("1", "true", "oui")
    tag = env("TAG")
    if not repo:
        print("GITHUB_REPOSITORY manquant", file=sys.stderr)
        return 2

    code, rels = gh(f"/repos/{repo}/releases?per_page=50", token)
    if code != 200 or not isinstance(rels, list):
        print(f"liste des versions illisible (HTTP {code}) : {rels}", file=sys.stderr)
        return 1
    rels = [x for x in rels if not x.get("draft")]
    if tag:
        rel = next((x for x in rels if x.get("tag_name") == tag), None)
    else:
        rel = next((x for x in rels if not x.get("prerelease")), None)
    if not rel:
        print(f"version {tag or '(dernière)'} introuvable sur GitHub : rien à annoncer")
        return 0
    tag = rel["tag_name"]
    current = parse_version(tag)
    if not current:
        print(f"étiquette {tag} sans numéro de version : rien à annoncer")
        return 0
    if rel.get("prerelease") and not force:
        print(f"{tag} est une version d'essai : pas d'annonce")
        return 0
    if any(a.get("name") == MARKER for a in rel.get("assets", [])) and not force:
        print(f"{tag} a déjà été annoncée ({MARKER} joint à la version) : rien à faire")
        return 0
    if not any(a.get("name") == "RustNgo.exe" for a in rel.get("assets", [])) and not force:
        print(f"{tag} n'a pas encore RustNgo.exe : annonce reportée")
        return 0

    older = [parse_version(x["tag_name"]) for x in rels
             if not x.get("prerelease") and parse_version(x.get("tag_name", "")) and parse_version(x["tag_name"]) < current]
    previous = max(older) if older else None

    with open(os.path.join(ROOT, "CHANGELOG.md"), encoding="utf-8") as f:
        secs = covered(changelog_sections(f.read()), current, previous)
    if not secs:
        print(f"{tag} absente du journal des versions : rien à annoncer")
        return 0

    r = Release(tag, rel.get("html_url") or f"https://github.com/{repo}/releases/tag/{tag}", secs, repo)
    texts = {
        "discord": text_discord(r),
        "telegram": text_telegram(r),
        "bluesky": text_short(r, 300),
        "x": text_short(r, 280),
        "mastodon": text_mastodon(r),
        "reddit": text_reddit(r),
        "youtube": text_youtube(r),
    }
    md = build_markdown(r, texts)
    with open(os.path.join(ROOT, MARKER), "w", encoding="utf-8") as f:
        f.write(md)
    print(md)

    results = []
    if not essai:
        for name, fn, t in (
            ("Discord", post_discord, texts["discord"]),
            ("Telegram", post_telegram, texts["telegram"]),
            ("Bluesky", post_bluesky, texts["bluesky"]),
            ("Mastodon", post_mastodon, texts["mastodon"]),
        ):
            try:
                res = fn(r, t)
            except Exception as e:  # un réseau en panne ne bloque pas les autres
                res = (False, f"erreur : {e}")
            if res is None:
                results.append(f"- {name} : non configuré")
            else:
                results.append(f"- {name} : {'publié' if res[0] else 'échec'} ({res[1]})")

        tried = [x for x in results if "non configuré" not in x]
        all_failed = tried and all(": échec" in x for x in tried)
        # repère « déjà annoncée » : annonces.md joint à la version (pas si tout a échoué : relancer réessaiera)
        if token and not all_failed:
            up = env("GITHUB_UPLOADS_URL", "https://uploads.github.com")
            code, _ = http("POST", f"{up}/repos/{repo}/releases/{rel['id']}/assets?name={MARKER}",
                           raw=md.encode("utf-8"), headers={
                               "Authorization": f"Bearer {token}",
                               "Accept": "application/vnd.github+json",
                               "Content-Type": "text/markdown; charset=utf-8"})
            results.append(f"- {MARKER} joint à la version : {'oui' if code == 201 else f'non (HTTP {code})'}")
    else:
        results.append("- essai : rien n'a été publié")

    report = "\n".join(results)
    print("\n" + report)
    summary(f"## Annonce de RustNgo {r.version}\n\n{report}\n\n<details><summary>Textes</summary>\n\n{md}\n</details>")
    return 1 if any(": échec" in x for x in results) else 0


if __name__ == "__main__":
    sys.exit(main())
