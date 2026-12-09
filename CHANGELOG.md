# Journal des versions

Le même contenu s'affiche dans RustNgo : Réglages > « Voir les nouveautés ».

## 0.2.24 (9 décembre 2026) : Processus WebView2 rangés sous RustNgo

- Dans le Gestionnaire des tâches de Windows, les processus WebView2 de RustNgo restent groupés sous « RustNgo », avec le nom de chaque page (« WebView2 : YouTube »…). Après un redémarrage, ils apparaissaient parfois seuls dans les processus en arrière-plan sous le nom « Microsoft Edge WebView2 », sans qu'on sache qu'ils venaient de RustNgo : la nouvelle fenêtre se raccrochait à ceux de l'ancienne, encore en train de se fermer.

## 0.2.23 (9 décembre 2026) : Téléchargements suivis jusqu'au bout et onglets déplaçables

- Un téléchargement continue d'avancer et de s'afficher quand tu changes d'onglet, et même si tu fermes l'onglet d'où il vient. Avant, l'onglet était mis en veille au bout de quelques minutes et la progression s'arrêtait.
- Panneau Téléchargements : vitesse et temps restant, boutons Pause et Reprendre. Un téléchargement coupé par la connexion reprend là où il s'était arrêté quand c'est possible, sinon « Relancer » le recommence.
- Quand un téléchargement se termine et que le panneau est fermé, un avis propose « Ouvrir » ou « Afficher dans le dossier ».
- Fermer RustNgo pendant un téléchargement demande d'abord confirmation. Le PC ne se met plus en veille tout seul tant qu'un téléchargement avance.
- Les onglets se déplacent à la souris, comme dans Chrome : prends-en un et glisse-le à sa nouvelle place. Au clavier : Ctrl+Maj+Page précédente ou Page suivante. Ctrl+Page précédente ou suivante passe d'un onglet à l'autre.

## 0.2.22 (5 décembre 2026) : Barre d'adresse et reprise de lecture

- Suggestions sous la barre d'adresse pendant la frappe : onglets ouverts, favoris, historique et recherche. Flèches pour choisir, Entrée pour ouvrir, Échap pour fermer la liste.
- Commandes depuis la barre : tape « téléch », « réglages », « vols » ou « nouveautés » pour y aller directement.
- Ctrl+Maj+A : chercher parmi les onglets ouverts.
- Page Nouvel onglet : « Reprendre la lecture » montre le dernier chapitre de chaque série, où tu t'es arrêté et depuis quand.
- Sur atsu.moe, les corrections et le vouvoiement sont retenus pour toute la série, et plus seulement pour un chapitre.

## 0.2.21 (5 décembre 2026) : Mises à jour sans fermer à la main

- Quand une nouvelle version est prête alors que RustNgo est ouvert, un avis propose « Redémarrer » : tout est enregistré et tes onglets sont rouverts.
- Lancer la nouvelle version sans fermer l'ancienne ne la laisse plus de côté : l'ancienne fenêtre propose aussitôt de redémarrer.

## 0.2.20 (5 décembre 2026) : Sécurité et fiabilité vérifiées de bout en bout

- Une page ne peut plus faire lire à RustNgo une image du PC ou du réseau local (box, caméra, NAS) : chaque redirection et chaque nom de serveur sont vérifiés.
- Quota par onglet : une page ne peut pas faire tourner la traduction en continu à son profit.
- La clé Travelpayouts est chiffrée pour ton compte Windows sur le disque.
- Modèles du traducteur du PC à version figée et vérifiés par empreinte : un fichier modifié ou abîmé est refusé puis retéléchargé.
- Navigation privée : aucune traduction, page ou phrase gardée sur le disque, et les sites visités n'apparaissent plus dans le journal.
- Une erreur imprévue pendant la lecture d'une image ne ferme plus le navigateur : elle est notée dans le journal.
- Plus rapide : la page passe à RustNgo les images qu'elle a déjà reçues (plus de second téléchargement), et les connexions vers Google resservent.
- Moins de ressources : 64 Mo d'images en mémoire au plus, libérés quand la traduction s'arrête ; pages gardées limitées à 300 Mo ; sous-titres analysés au plus 4 fois par seconde.
- Les gros fichiers de sous-titres (plus de 64 Ko) sont traduits aussi.
- Réglages : une note dit clairement ce qui part chez Google et ce qui reste sur le PC.

## 0.2.19 (5 décembre 2026) : Page des nouveautés

- Cette page : tout ce qui a changé, version par version, avec un tri par sujet.
- Après chaque mise à jour, un avis dans la barre propose de la voir. On la retrouve aussi dans les Réglages (« Voir les nouveautés »).

## 0.2.18 (5 décembre 2026) : Lecture continue et traductions plus justes

- Les pages suivantes se traduisent pendant le défilement : certains lecteurs (atsu.moe) réécrivent l'adresse en continu, et tout repartait de zéro.
- Lettres mal lues corrigées avec un dictionnaire anglais : « ANP » devient AND, « WAITIN& » devient WAITING, « PIPN'T » devient DIDN'T.
- Le traducteur du PC ne saute plus de phrase dans les bulles qui en ont plusieurs, et va environ trois fois plus vite.
- Bulles ombrées : le français recouvre tout le texte d'origine et suit l'ombre de la bulle ; le gras se décide pour la page entière.
- Filigranes et décor lus comme du texte ne sont plus traduits.
- Une page en échec est retentée toute seule, deux fois au plus.

## 0.2.17 (5 décembre 2026) : Images AVIF

- Les pages en AVIF (atsu.moe) sont décodées par l'onglet lui-même : plus besoin de l'extension AV1 de Windows.
- L'outil « Entourer une bulle oubliée » marche aussi sur ces images.

## 0.2.16 (5 décembre 2026) : Traducteur sur le PC

- Un traducteur qui tourne sur ton PC, sans Internet ni limite, prend le relais quand Google refuse.
- Nouveau réglage « Service de traduction » : Google puis le PC (conseillé), le PC uniquement, ou Google uniquement.
- Les modèles de langue se téléchargent une seule fois, à la première utilisation de chaque langue.

## 0.2.15 (5 décembre 2026) : Google plus fiable

- Quand le premier service de Google refuse, le second prend la suite pendant 30 minutes.

## 0.2.14 (5 décembre 2026) : Sous-titres et texte des pages

- Sous-titres des vidéos traduits en français : fichiers .vtt, .srt et .ass, pistes des vidéos, sous-titres affichés par les lecteurs.
- Sur YouTube, la traduction automatique du lecteur est choisie quand elle existe.
- Bouton « Traduire le texte de la page » (menus, résumés, commentaires), automatique sur les pages dans une autre langue.

## 0.2.13 (5 décembre 2026) : Bulles en attente

- Quand Google ne répond pas, les bulles restées sans traduction sont retraduites un peu plus tard, sans rien faire.

## 0.2.12 (5 décembre 2026) : Bulles oubliées et navigation plus rapide

- « Entourer une bulle oubliée » : tu entoures à la souris une bulle que RustNgo a ratée, et elle est traduite.
- Vidéos légères : les sites envoient un format que la carte graphique décode elle-même (moins de processeur, de chauffe et de batterie).
- La page suivante se prépare quand la souris reste sur un lien.
- Les onglets en arrière-plan prennent moins de mémoire.

## 0.2.11 (4 décembre 2026) : Plus de superpositions

- Les traductions d'une page précédente ne se superposent plus aux nouvelles (lecteurs qui recyclent leurs images).
- Taille du texte mieux ajustée dans les bulles écrites en capitales.

## 0.2.10 (4 décembre 2026) : Texte à la bonne taille, noms gardés

- Le français ne sort plus des bulles, n'est jamais plus gros que l'original, et n'est en gras que si l'original l'est.
- Noms et clans gardés tels quels (Jegal, Namgung…), avec une lecture coréenne pour les noms d'origine chinoise.
- Traductions gardées en mémoire : une page déjà vue s'affiche tout de suite.
- Option « Garder les pages pour améliorer » : les pages traduites restent sur ce PC pour corriger les erreurs.

## 0.2.9 (4 décembre 2026) : Traduction des scans

- Bouton 文A : traduit en français les manhwa, manga, manhua et scans anglais, directement sur l'image.
- Clique sur une bulle pour corriger sa traduction : RustNgo s'en souvient pour toute la série.
- Vouvoiement réglable série par série.
- Installation guidée de la lecture du coréen, du japonais ou du chinois dans Windows.

## 0.2.8 (4 décembre 2026) : Lecteurs vidéo

- Le bouclier liste les lecteurs vidéo de la page, avec leurs règles et un rapport à copier en cas de souci.
- Si les listes de filtres ne peuvent pas être mises à jour, les copies déjà sur le PC sont utilisées.

## 0.2.7 (4 décembre 2026) : Prix des vols dans RustNgo

- Les prix s'affichent directement dans la page Vols (données Aviasales), du moins cher au plus cher.
- Calendrier des prix par jour, filtres (escales, heure de départ, budget) et vols directs seulement.
- Bouton « Suivre le prix » : RustNgo prévient quand le prix baisse.

## 0.2.6 (4 décembre 2026) : Mises à jour automatiques

- Les nouvelles versions s'installent toutes seules au lancement suivant.
- Calques de pub posés sur les lecteurs vidéo retirés : le clic va directement à la vidéo.
- Connexion de la clé Travelpayouts pour les prix des vols.

## 0.2.5 (4 décembre 2026) : Vols pas chers

- Bouton avion : à partir de ta ville, RustNgo trouve les aéroports dans un rayon choisi et prépare les recherches triées par prix (Kayak, Skyscanner, Google Vols).
- Liste des pièges à vérifier avant de payer (bagages, abonnements ajoutés, billets séparés).

## 0.2.4 (4 décembre 2026) : Navigateur par défaut

- Un bouton dans les Réglages fait de RustNgo ton navigateur par défaut : les liens des autres applications s'ouvrent dans un nouvel onglet.

## 0.2.3 (4 décembre 2026) : Sécurité des sites

- Le cadenas devient orange ou rouge quand un site montre des signes de faille : bibliothèques avec failles connues, erreurs de base de données affichées, mots de passe envoyés sans chiffrement, logiciel serveur en fin de vie.
- Analyse passive : RustNgo lit seulement ce que la page affiche, rien n'est envoyé au site.

## 0.2.2 (4 décembre 2026) : Pop-ups des lecteurs vidéo

- Fenêtres surgissantes bloquées aussi dans les lecteurs vidéo intégrés, y compris les régies qui changent de domaine en permanence.
- Programmes au démarrage classés par compte (le tien ou tous les utilisateurs).

## 0.2.1 (4 décembre 2026) : Favoris et page Nouvel onglet

- Favoris (Ctrl+D) et panneau des favoris (Ctrl+Maj+O).
- Import des favoris et de l'historique depuis Chrome, Edge, Brave ou Vivaldi.
- Page Nouvel onglet avec tes favoris et tes sites les plus visités ; plein écran avec F11.
- Filtre réseau : les régies publicitaires sont coupées avant même la connexion.

## 0.1.5 (4 décembre 2026) : Fiabilité

- Blocage des pubs plus fiable dès l'ouverture d'un onglet.
- L'assistant Claude n'a jamais accès aux onglets privés.

## 0.1.4 (4 décembre 2026) : Pubs bloquées dès le premier chargement

- Garde anti-pubs installée avant chaque page : les pubs « in-page push » sont bloquées dès le premier chargement.

## 0.1.3 (4 décembre 2026) : Bouclier

- Bloqueur renforcé contre les fausses alertes publicitaires (« Updates Available »).
- Le bouclier liste les sites tiers contactés par la page, avec un bouton « Bloquer ».
- Une seule fenêtre RustNgo à la fois.

## 0.1.2 (4 décembre 2026) : Première version

- Navigateur léger sur le moteur Edge WebView2, avec bloqueur de pubs et de pisteurs intégré.
- Navigation privée dans le même onglet (Ctrl+Maj+N), historique, téléchargements.
- Panneau « Nettoyage et optimisation » : fichiers temporaires, programmes au démarrage, point de restauration.
- Panneau « Claude » : accès optionnel de l'assistant, désactivé par défaut.
