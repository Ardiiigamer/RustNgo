#!/usr/bin/env python3
"""Polices des bulles de scans : fabrication des fichiers de assets/fonts/ et contrôle des lettres.

Toutes les polices sont sous licence SIL Open Font License 1.1 (texte dans assets/fonts/*-OFL.txt).
Sources : dépôt Google Fonts (https://github.com/google/fonts, dossier ofl/), fichiers vérifiés par SHA-256.

    pip install fonttools brotli
    python3 tools/polices.py fabriquer <dossier des polices d'origine>   # refait assets/fonts/*.woff2
    python3 tools/polices.py verifier                                   # chaque police a-t-elle toutes les lettres ?

« verifier » échoue (code 1) s'il manque une lettre d'une langue cible dans une police qui la sert.
"""
import hashlib
import io
import os
import sys

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

ICI = os.path.dirname(os.path.abspath(__file__))
SORTIE = os.path.join(ICI, '..', 'assets', 'fonts')

# fichiers d'origine (ofl/<dossier>/<fichier> dans le dépôt Google Fonts), récupérés le 15 décembre 2026
ORIGINES = {
    'ShantellSans[BNCE,INFM,SPAC,wght].ttf': ('shantellsans', '1284736'),
    'ShantellSans-Italic[BNCE,INFM,SPAC,wght].ttf': ('shantellsans', '1532432'),
    'PatrickHand-Regular.ttf': ('patrickhand', '214772'),
    'Bangers-Regular.ttf': ('bangers', '93148'),
    'ZCOOLKuaiLe-Regular.ttf': ('zcoolkuaile', '1514968'),
}

# ---------------------------------------------------------------- lettres de chaque langue cible

LETTRES = {
    'fr': 'abcdefghijklmnopqrstuvwxyzàâæçéèêëîïôœùûüÿ' 'ABCDEFGHIJKLMNOPQRSTUVWXYZÀÂÆÇÉÈÊËÎÏÔŒÙÛÜŸ'
          '0123456789' '.,;:!?…«»“”‘’\'"-–—()' '  ',
    'tr': 'abcçdefgğhıijklmnoöprsştuüvyzâîû' 'ABCÇDEFGĞHIİJKLMNOÖPRSŞTUÜVYZÂÎÛ'
          '0123456789' '.,;:!?…“”‘’\'"-–—()',
    'en': 'abcdefghijklmnopqrstuvwxyz' 'ABCDEFGHIJKLMNOPQRSTUVWXYZ' '0123456789' '.,;:!?…“”‘’\'"-–—()',
}


def gb2312_niveau1():
    """Les 3 755 caractères chinois courants (GB2312, premier niveau : octets B0A1 à D7F9)."""
    out = []
    for hi in range(0xB0, 0xD8):
        for lo in range(0xA1, 0xFF):
            try:
                c = bytes([hi, lo]).decode('gb2312')
            except UnicodeDecodeError:
                continue
            out.append(c)
    return ''.join(out)


PONCT_CHINOISE = '，。、；：？！“”‘’（）《》〈〉「」『』【】…—·～　' + ''.join(chr(c) for c in range(0xFF01, 0xFF5F))
LETTRES['zh'] = gb2312_niveau1() + PONCT_CHINOISE + '0123456789'

# lettres gardées dans les polices latines : tout le latin du français, du turc et de l'anglais, et plus
# (latin-1 complet pour les noms étrangers ; du latin étendu, seulement ce que le français et le turc utilisent)
LATIN = ([*range(0x20, 0x7F), *range(0xA0, 0x100), *(ord(c) for c in 'ĞğİıŞşŒœŸ')]
         + [0x2009, 0x202F, 0x2013, 0x2014, 0x2018, 0x2019, 0x201A, 0x201C, 0x201D, 0x201E, 0x2022, 0x2026,
            0x2039, 0x203A, 0x20AC, 0x2122, 0x266A, 0x266B])
CHINOIS = sorted({ord(c) for c in LETTRES['zh']} | set(range(0x20, 0x7F)) | {0x2026, 0x2014, 0x201C, 0x201D, 0x2018, 0x2019, 0xB7})

# police servie par RustNgo → (fichier, langues qu'elle doit couvrir)
POLICES = {
    'rng-dialogue.woff2': ('Shantell Sans Bold', ['fr', 'tr', 'en']),
    'rng-texte.woff2': ('Shantell Sans', ['fr', 'tr', 'en']),
    'rng-narration.woff2': ('Shantell Sans Italic', ['fr', 'tr', 'en']),
    'rng-pensee.woff2': ('Patrick Hand', ['fr', 'tr', 'en']),
    'rng-cri.woff2': ('Bangers', ['fr', 'tr', 'en']),
    'rng-chinois.woff2': ('ZCOOL KuaiLe', ['zh']),
}


def espace_fine(font):
    """Le français met une espace fine insécable (U+202F) avant ? ! : ces polices n'en ont pas :
    elle prend le dessin de l'espace insécable, pour ne pas passer par une autre police."""
    for t in font['cmap'].tables:
        if t.isUnicode() and 0xA0 in t.cmap and 0x202F not in t.cmap:
            t.cmap[0x202F] = t.cmap[0xA0]


def reduire(font, unicodes, dest):
    opts = subset.Options()
    opts.flavor = 'woff2'
    # formes utiles aux bulles seulement (le turc a besoin de locl)
    opts.layout_features = ['kern', 'liga', 'locl', 'calt', 'case', 'rlig', 'ccmp', 'mark', 'mkmk']
    opts.name_IDs = ['*']
    opts.name_languages = ['*']
    opts.notdef_outline = True
    opts.hinting = False
    opts.desubroutinize = True
    s = subset.Subsetter(opts)
    s.populate(unicodes=unicodes)
    s.subset(font)
    font.flavor = 'woff2'
    font.save(dest)
    print(f'{os.path.basename(dest)} : {os.path.getsize(dest) // 1024} Ko')


def fabriquer(src):
    for nom, (_, taille) in ORIGINES.items():
        p = os.path.join(src, nom)
        if not os.path.exists(p) or str(os.path.getsize(p)) != taille:
            sys.exit(f'{nom} manquant ou différent (attendu : {taille} octets)')
        print(nom, hashlib.sha256(open(p, 'rb').read()).hexdigest())
    os.makedirs(SORTIE, exist_ok=True)

    def var(nom, wght):
        f = TTFont(os.path.join(src, nom))
        # graisse fixée, axes d'écriture (rebond, informalité, espacement) à leur valeur par défaut
        return instancer.instantiateVariableFont(f, {'wght': wght, 'INFM': 0, 'BNCE': 0, 'SPAC': 0}, updateFontNames=True)

    for dest, f in [('rng-dialogue.woff2', var('ShantellSans[BNCE,INFM,SPAC,wght].ttf', 700)),
                    ('rng-texte.woff2', var('ShantellSans[BNCE,INFM,SPAC,wght].ttf', 400)),
                    ('rng-narration.woff2', var('ShantellSans-Italic[BNCE,INFM,SPAC,wght].ttf', 400)),
                    ('rng-pensee.woff2', TTFont(os.path.join(src, 'PatrickHand-Regular.ttf'))),
                    ('rng-cri.woff2', TTFont(os.path.join(src, 'Bangers-Regular.ttf')))]:
        espace_fine(f)
        reduire(f, LATIN, os.path.join(SORTIE, dest))
    reduire(TTFont(os.path.join(src, 'ZCOOLKuaiLe-Regular.ttf')), CHINOIS, os.path.join(SORTIE, 'rng-chinois.woff2'))


def verifier():
    bon = True
    for fichier, (nom, langues) in POLICES.items():
        p = os.path.join(SORTIE, fichier)
        cmap = TTFont(p).getBestCmap()
        for l in langues:
            manque = sorted({c for c in LETTRES[l] if ord(c) not in cmap})
            if manque:
                bon = False
                print(f'{fichier} ({nom}) : {len(manque)} lettre(s) du {l} manquante(s) : {"".join(manque[:40])}')
            else:
                print(f'{fichier} ({nom}) : {l} complet ({len(set(LETTRES[l]))} caractères)')
    return bon


if __name__ == '__main__':
    if len(sys.argv) >= 3 and sys.argv[1] == 'fabriquer':
        fabriquer(sys.argv[2])
        sys.exit(0 if verifier() else 1)
    elif len(sys.argv) >= 2 and sys.argv[1] == 'verifier':
        sys.exit(0 if verifier() else 1)
    print(__doc__)
    sys.exit(2)
