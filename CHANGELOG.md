# Journal des versions

Le même contenu s'affiche dans RustNgo : menu ⋮ > Plus d'outils > « Nouveautés ».

## 0.9.3 (20 décembre 2026) : Affichage Linux plus sûr

- Linux : avec le pilote NVIDIA, RustNgo coupe tout seul le rendu de WebKit qui fait saccader ou rester blanche la fenêtre (surtout sous Wayland).
- Nouveau réglage Paramètres > Performances > « Affichage des pages » : Automatique, Compatible, Sans accélération graphique, ou Passer par XWayland. Il prend effet au démarrage suivant.
- Si un lancement s'arrête avant d'afficher sa première page, le suivant prend tout seul un affichage plus sûr et le dit. Le mode utilisé est noté dans debug.log.

## 0.9.2 (19 décembre 2026) : Fichiers réparés, banc d’essai

- Un réglage illisible ne remet plus tous les réglages à zéro : seul ce réglage revient par défaut, le reste est gardé. Même chose pour les favoris, l'historique et la session : une ligne abîmée est écartée, pas toute la liste.
- Chaque enregistrement garde la version précédente en copie de secours et passe d'abord sur le disque : après une coupure de courant, RustNgo reprend la dernière version lisible. Un fichier abîmé est gardé à côté, et un message dit ce qui a été réparé.
- Banc d'essai : « RustNgo --banc sites.json » ouvre chaque site avec puis sans bloqueur et note chargement, page blanche, erreurs, pubs visibles, mur anti-bloqueur et captures, plus des essais de fonctions (retour, avance, fenêtres de connexion, zoom, navigation privée). Il tourne aussi dans GitHub, sous Windows et Linux.

## 0.9.1 (17 décembre 2026) : Fonctions à la carte, bouclier allégé, extensions vérifiées

- Paramètres > Fonctions : coupe ce qui ne te sert pas (vols, traduction des scans, bibliothèque, extensions, nettoyage du PC, téléphone, accès Claude). Une fonction coupée disparaît de la barre, des menus et de la barre d’adresse, et ne tourne plus en arrière-plan.
- Menu ⋮ plus court : les outils plus rares (mode lecture, capture, lecture à voix haute, nettoyage, téléphone, Claude, nouveautés) sont rangés dans « Plus d’outils ».
- Le bouclier montre d’abord le site : sécurité, éléments bloqués et réglages du site. Le détail (sites tiers, statistiques, listes) se déplie à la demande, et les réglages généraux sont à un clic.
- Extensions vérifiées : chaque extension affiche « Compatible », « Compatible en partie » ou « Ancien format », avec ce qui manquera dans RustNgo. Celles qui font doublon avec une fonction intégrée (bloqueur de pubs, mode sombre, traduction, SponsorBlock…) sont signalées. Une extension à l’ancien format refusée par le moteur est expliquée clairement.
- Vols pas chers plus léger : départ et destination côte à côte, aéroports proches réglés en une ligne, filtres secondaires et conseils avant de payer repliés.

## 0.9.0 (15 décembre 2026) : Navigateur épuré : réglages rapides, page Paramètres, barre d’outils à la carte ; YouTube rapide avec le bloqueur

- Le bouton ⚙ ouvre des réglages rapides sur le côté : couleur, mode sombre, barre de favoris, langue de traduction, bloqueur, mode économie, et des raccourcis vers les autres panneaux.
- Tous les paramètres sont dans un onglet « Paramètres », rangés par thème (Général, Recherche, Apparence, Langue et traduction, Confidentialité, Bloqueur…), avec une recherche. On y arrive par « Tous les paramètres » ou par le menu ⋮. « Plus » à côté d’un thème des réglages rapides ouvre directement la bonne page.
- Barre d’outils épurée et à la carte : nouveau menu ⋮ avec toutes les fonctions. Chaque bouton s’affiche ou se cache (menu ⋮ > Barre d’outils, clic droit sur un bouton, ou Paramètres > Apparence). Les boutons des téléchargements et de la traduction réapparaissent seuls quand ils servent.
- YouTube avec le bloqueur actif : la page pouvait mettre très longtemps à charger, ou ne jamais finir. Les correctifs anti-pubs de YouTube se rappelaient les uns les autres (plus d’un million d’appels pour une page) ; chacun ne travaille plus qu’une fois, et YouTube charge aussi vite que sans bloqueur.
- Une page ne reçoit plus deux fois les correctifs du bloqueur après une redirection (youtube.com → www.youtube.com, par exemple).

## 0.8.1 (15 décembre 2026) : Extensions plus faciles à installer, YouTube, traduction en turc et en chinois mieux écrite

- Extensions : le bouton « Ajouter à Chrome » du Chrome Web Store installe maintenant l’extension dans RustNgo, au lieu de lancer un téléchargement bloqué à 0 octet. Les grosses extensions passent aussi : AdBlock, avec ses 340 Mo de listes, était refusée.
- Extensions : sur la page d’une extension déjà installée, le bouton de la barre d’adresse indique « Installée dans RustNgo ✓ » et ouvre le menu des extensions.
- Téléchargements : « Annuler » arrête aussi un téléchargement bloqué, qui peut ensuite être retiré de la liste.
- Barre d’adresse : elle affiche toujours l’adresse de la page, même après un clic dans la barre puis dans la page.
- YouTube : le bloqueur reprend la méthode des listes de uBlock Origin contre le message « Les bloqueurs de publicité ne respectent pas les conditions d’utilisation » (réponses du lecteur sans pubs, contexte de lecture accepté par YouTube). Les listes se mettent à jour chaque jour : leurs correctifs pour YouTube changent souvent.
- YouTube : si la lecture est coupée malgré tout, RustNgo l’indique dans la page et propose de réessayer avec des listes téléchargées à l’instant, ou d’autoriser les pubs sur YouTube. Une page ouverte au démarrage avant le bloqueur est rechargée dès qu’il est prêt : elle n’avait pas ses correctifs.
- Gestionnaire des tâches de Windows : après un redémarrage (mise à jour comprise), les processus WebView2 de l’ancienne fenêtre encore ouverts au bout de 6 secondes sont fermés, et ceux de la nouvelle fenêtre restent groupés sous RustNgo.
- Scans : nouvelles polices dessinées à la main, avec toutes les lettres du turc (ğ, ı, İ, ş) et du français, et une police chinoise (ZCOOL KuaiLe) chargée seulement quand on traduit vers le chinois. Majuscules turques justes (i → İ, ı → I), ponctuation chinoise jamais en début de ligne.
- Scans : un mot n’est plus coupé en deux dans une bulle quand il peut tenir entier en écrivant à peine plus petit (« Namgung’un » reste d’un seul tenant).
- Langue de traduction changée dans les Réglages : la page ouverte se retraduit sans recharger (bulles, texte de la page, sous-titres), et les chapitres suivants arrivent dans la nouvelle langue.

## 0.7.0 (15 décembre 2026) : Barre de favoris, extensions de Chrome et d’Edge, scans traduits en turc

- Barre de favoris sous la barre d’adresse : toujours, seulement sur les nouveaux onglets ou jamais (clic droit sur la barre, ou Favoris). Ses dossiers s’ouvrent en menu avec « Tout ouvrir », les favoris se rangent par glisser-déposer et un lien glissé dessus devient un favori.
- Favoris : chaque favori se modifie (nom, adresse, dossier) depuis le panneau ou par clic droit sur la barre, et garde l’icône du site. Les favoris importés de Chrome, Edge, Brave ou Vivaldi retrouvent leur barre.
- Extensions de Chrome et d’Edge (version Windows) : sur la page d’une extension du Chrome Web Store ou d’Edge Add-ons, le bouton « Ajouter à RustNgo » l’installe. Bloqueurs de pub, gestionnaires de mots de passe comme Proton Pass, contrôle de vitesse des vidéos… gardent leur identifiant d’origine.
- Extensions : un bouton par extension dans la barre d’outils ouvre sa fenêtre, et le panneau Extensions sert à les activer, épingler, régler ou retirer, ou à charger une extension décompressée.
- Traduction des scans : la langue d’arrivée se choisit dans le panneau des scans ou dans Réglages > Performances (langue de l’interface, français, anglais, chinois ou turc). Le turc passe par Google : le traducteur du PC n’a pas de modèle turc.

## 0.6.3 (10 décembre 2026) : Texte bien centré dans les bulles, page Vols sous Linux

- Traduction des scans : le texte traduit est centré dans la bulle, lisible et loin de son contour. Dans une bulle ovale, RustNgo essaie plusieurs formes de texte et garde celle qui donne les plus grandes lettres ; dans une bulle hérissée, il garde plus de marge.
- Traduction des scans : tout l’intérieur d’une bulle unie est repeint, aussi les points de suspension et les bouts de lettres que la lecture n’avait pas vus, et une bulle hérissée n’a plus de rectangle grisé sur ses pointes.
- Traduction des scans : une relecture qui remplace le texte au lieu de le corriger est écartée (les pointes d’une bulle hérissée lues comme des lettres).
- Linux : la page Vols pas chers fonctionne de nouveau. Ses réglages n’arrivaient pas jusqu’à elle et un morceau de script s’affichait en haut de la page.

## 0.6.2 (10 décembre 2026) : Bulles oubliées, bégaiements, lettres mieux lues

- Traduction des scans : les bulles et les lignes que la lecture avait sautées sont retrouvées. Chaque bulle blanche où il reste de l’encre non lue est relue seule, agrandie, le dessin autour effacé (« I’M HANSLER, » lu sans le « WHY? » du dessous, « WH-WHAT THE—?! » pas lu du tout).
- Traduction des scans : d’autres lettres confondues sont corrigées, C lu pour G (« IS COINC ON » → GOING ON) et U lu pour H (« MONSTER UUNTERS » → HUNTERS, « OF TUE » → THE), ainsi que « WAY HAVEN’T THEY » → WHY. Une correction ne change jamais plus d’une lettre sur deux.
- Traduction des scans : un bégaiement (« WH-WHAT », « WA... WHO ») ne fausse plus la traduction et se retrouve en français (« Q... Qui êtes-vous ? »). La vague finale est gardée (« EXCUSE ME~ » → « Excusez-moi~ »), un tiret long lu comme un trait d’union est rétabli (« US-THEY’VE ») et « HAN... ? » devient « Hein ? ».
- Traduction des scans : un morceau de filigrane coupé par le bord de l’image (« ROKAR » pour ROKARICOMICS.COM) n’est plus traduit.

## 0.6.1 (10 décembre 2026) : Vols sans compte, copie du texte, scans mieux traduits

- Traduction des scans : une lettre mal lue est aussi corrigée d’après les mots voisins (« SMUT UP » → SHUT UP, « CAN 60 BACK » → GO BACK, « ONE MUS BE » → MUST BE, « COOL YOUR HEAP » → HEAD), et les mots coupés en deux sont recollés (« TROUBLESO ME »). Les débris du décor (« CHARCOAL/ / ») sont retirés.
- Traduction des scans : une traduction inventée par le traducteur du PC à partir de bruit (« Les données sont disponibles sur le site internet… ») n’est plus affichée ; la bulle garde son texte.
- Traduction des scans : une phrase coupée entre deux bulles (« … THAT THE FACT WE FELL » puis « INTO THE TRAP. ») est traduite d’un seul tenant, puis répartie entre les bulles.
- Traducteur du PC : il traduit aussi vers l’anglais et le chinois, comme l’interface de RustNgo (modèle anglais → chinois téléchargé une seule fois). Il arrive avec l’archive complète de la 0.6.1 : la mise à jour automatique ne remplace que RustNgo.exe.
- Traduction des scans : les lettres mal lues dans les polices de BD anglaises sont mieux corrigées (« STUMGLEP » → STUMBLED, « 800K » → BOOK, « MV » → MY, « T SENSE » → I SENSE…), d’après les pages gardées pour l’étude.
- Traduction des scans avec RustNgo en anglais ou en chinois : les répliques courtes ne sortent plus en français, les scans déjà dans la langue de RustNgo ne sont plus « traduits », et les corrections gardent la ponctuation de la langue.
- Sur les sites qui empêchent de sélectionner ou de copier leur texte, l’interrupteur « Sélection et copie » du bouclier les débloque pour ce site (ou Alt+Maj+C).
- La page Vols marche sans compte Travelpayouts : la recherche « Un trajet » à dates précises s’ouvre sur Aviasales, avec les prix en direct. Avec une clé, les prix s’affichent toujours dans RustNgo.
- Liens partenaires officiels de Travelpayouts quand l’identifiant partenaire et le numéro du projet sont renseignés (nouveau champ « Numéro du projet »).
- L’identifiant partenaire et le numéro du projet se changent sans recoller la clé.

## 0.6.0 (10 décembre 2026) : RustNgo en anglais et en chinois

- L’interface existe maintenant en anglais et en chinois simplifié, en plus du français : RustNgo prend la langue du système, et Réglages › Langue permet d’en choisir une autre.
- Les pages, les sous-titres et les scans sont traduits dans la langue de l’interface.
- L’appli Android suit la langue du téléphone, et ses Réglages permettent d’en choisir une autre.
- Mode sombre des sites sous Windows : les images, vidéos et fonds d’image gardent leurs vraies couleurs (RustNgo utilise maintenant le mode sombre intégré au moteur de WebView2). Corrigé.
- Sous Linux, les aides de RustNgo dans les pages (mode sombre des sites, gestes de souris, sous-titres traduits, SponsorBlock, recherche dans le texte des pages visitées) ne démarraient pas. Corrigé, et le mode sombre n’inverse plus les images dans un cadre « picture » ni les fonds d’image.

## 0.5.2 (10 décembre 2026) : RustNgo dans la barre des tâches de Windows

- Clic droit sur RustNgo dans la barre des tâches (ou le menu Démarrer) : Nouvel onglet, Nouvel onglet privé, Vols pas chers, Bibliothèque de scans et À lire plus tard, en un clic.
- La progression des téléchargements s’affiche sur le bouton de RustNgo dans la barre des tâches (vert pendant le téléchargement, jaune en pause).
- Un téléchargement fini pendant que tu es dans une autre fenêtre : le bouton de RustNgo clignote dans la barre des tâches.

## 0.5.1 (10 décembre 2026) : Statistiques, lecture à voix haute et articles hors ligne

- Statistiques du bloqueur : ce qui a été bloqué aujourd’hui, sur 7 et 30 jours, les domaines les plus bloqués et une estimation des téléchargements évités (panneau Bloqueur sur le PC, Réglages sur le téléphone). Tout reste sur l’appareil ; en navigation privée, les domaines ne sont pas notés.
- « Lire plus tard » : dans le mode lecture (ou Alt+L), le texte de l’article est gardé sur l’appareil et se lit même sans connexion. La liste est dans Favoris › À lire plus tard (menu ⋮ sur le téléphone).
- Android : mode lecture des articles et « Écouter la page », avec la voix du téléphone.
- Linux : la lecture à voix haute utilise espeak-ng quand la page n’a pas de voix française (sudo apt install espeak-ng), et le compteur du bloqueur compte aussi ce que bloquent les règles du moteur des pages.
- Lecture d’une sélection à voix haute : la petite barre Pause / Arrêter reste affichée pendant la lecture.
- Barre d’adresse : la liste des suggestions ne se rouvre plus quand on appuie sur Entrée juste après avoir tapé.

## 0.5.0 (10 décembre 2026) : Le téléphone et le PC synchronisés

- Synchronisation entre le PC et le téléphone : favoris, historique, lectures de scans (chapitre et endroit où tu t’es arrêté) et onglets ouverts. Tout passe directement par ton Wi-Fi, chiffré : rien ne passe par Internet ni par un serveur.
- Pour l’activer : sur le PC, Réglages > « Synchroniser avec le téléphone », puis « Associer un téléphone » ; sur le téléphone, menu ⋮ > « Synchroniser avec le PC ». Un code à 6 chiffres s’affiche des deux côtés : s’il est identique, accepte. Désactivée, RustNgo n’écoute pas sur le réseau.
- Un favori ajouté ou retiré d’un côté l’est aussi de l’autre. Les onglets ouverts sur le téléphone s’affichent dans le panneau Téléphone du PC, et ceux du PC dans le menu du téléphone. Les onglets privés ne sont jamais envoyés.
- Android : « Traduire la page en français » dans le menu, sous-titres des vidéos traduits (réglage), mode sombre des sites qui n’en ont pas, et « Mes lectures » pour reprendre une série de scans au bon chapitre, au bon endroit.
- Linux : la traduction des scans arrive, avec la lecture de texte Tesseract (RustNgo indique la commande à lancer s’il manque une langue).
- Linux : le bloqueur travaille aussi dans le moteur des pages (mêmes listes de filtres que sous Windows), en plus du filtre réseau, et un paquet .deb est publié pour Ubuntu et Debian.

## 0.4.0 (9 décembre 2026) : RustNgo sur Linux, Android à jour

- Première version Linux : le même RustNgo que sous Windows (onglets, groupes, panneaux, historique, favoris, téléchargements, vols, traduction des pages, mode lecture, accès Claude), avec le moteur WebKitGTK. Installation pour ton compte avec « installer.sh », mises à jour vérifiées comme sous Windows.
- Sous Linux, les pubs sont coupées par le filtre réseau local de RustNgo et leurs emplacements masqués dans les pages. La traduction des scans et les outils propres à Windows arriveront plus tard.
- Android : l'appli cherche ses mises à jour sur GitHub (une fois par jour, ou depuis les réglages), vérifie l'empreinte du fichier, puis Android te demande de confirmer l'installation.
- Android : la page Vols affiche les prix avec ta clé Travelpayouts (gardée chiffrée par Android) et vérifie tes alertes de prix, comme sous Windows.
- Android : la barre d'adresse propose tes favoris et les pages déjà visitées pendant que tu tapes.
- Un seul numéro de version pour Windows, Linux et Android.

## 0.3.8 (9 décembre 2026) : Claude pilote mieux RustNgo

- Accès Claude : ses clics et sa saisie arrivent comme une vraie souris et un vrai clavier, donc ils marchent aussi sur les sites exigeants (Discord, éditeurs de texte riches), retours à la ligne compris.
- Deux nouveaux gestes pour Claude, toujours avec ta confirmation : le clic droit (menus contextuels) et les touches (Entrée, Échap, flèches…).
- Claude voit les cases à cocher, choix et interrupteurs des pages avec leur état (coché ou non).
- La connexion avec l'appli Claude passe maintenant par RustNgo lui-même, et se met donc à jour avec lui : panneau Claude > « Mettre à jour la connexion ». Elle marche aussi avec l'appli Claude du Microsoft Store.
- Mises à jour : une version publiée avec un nom comme « RustNgo_v0.3.8 » est reconnue, et l'installation ne bloque plus quand l'appli Claude utilise RustNgo.

## 0.3.7 (9 décembre 2026) : Choisir sa version

- Réglages > Système > « Voir les versions disponibles » : la liste des versions publiées sur GitHub, avec leur date et un résumé. Tu peux passer à une plus récente ou revenir à une plus ancienne si une nouveauté ne te plaît pas.
- Chaque version est vérifiée avant d'installation (empreinte publiée sur GitHub), puis RustNgo propose de redémarrer : tes onglets sont rouverts.
- Après un retour à une version plus ancienne, les mises à jour automatiques se mettent en pause pour qu'elle ne soit pas remplacée. « Revenir aux mises à jour automatiques » les relance.

## 0.3.6 (9 décembre 2026) : Déplacer les onglets à la souris

- Glisser un onglet pour changer sa place marche vraiment : le clic donnait aussitôt le clavier à la page, et la barre d'onglets croyait que le bouton de la souris était relâché. La page reprend le clavier quand tu lâches l'onglet.

## 0.3.5 (9 décembre 2026) : Corrections

- Vidéo flottante, gestes de souris, « Suivre la série » et capture d'une zone ne marchaient pas quand le mode sombre des sites était actif : l'aide de RustNgo dans les pages s'arrêtait avant même que la page existe. Corrigé.
- YouTube : l'avis « Passage sponsorisé passé » s'affiche bien (YouTube refusait la façon dont il était construit).
- « Redémarrer » après une mise à jour lançait la nouvelle version plusieurs fois au lieu d'une. Corrigé.

## 0.3.4 (9 décembre 2026) : Plus de barre de titre Windows

- Comme dans Chrome : la barre blanche de Windows en haut a disparu, les onglets montent tout en haut et les boutons Réduire, Agrandir et Fermer sont au bout de la rangée d'onglets. Plus de place pour les pages, et la barre suit le thème clair ou sombre.
- Pour déplacer la fenêtre, attrape la zone libre à droite des onglets ; double-clic pour l'agrandir ou la remettre à sa taille. Les bords redimensionnent la fenêtre comme avant, et la glisser contre un bord de l'écran la range toujours sur une moitié.
- Onglets sur le côté : les trois boutons sont au bout de la barre d'adresse.

## 0.3.3 (9 décembre 2026) : Sauvegarde, mises à jour automatiques, mode économie et thème

- Sauvegarde complète (Réglages > Système) : un fichier dans Téléchargements avec tes réglages, favoris, séries suivies, lectures en cours, onglets et, si tu veux, l'historique. « Restaurer une sauvegarde… » le relit, sur ce PC ou un autre, sans rien effacer de ce qui y est déjà. Les clés secrètes n'y sont jamais.
- Mises à jour automatiques : RustNgo regarde de temps en temps si une nouvelle version est publiée sur la page GitHub du projet, la télécharge, vérifie son empreinte, puis te propose de redémarrer. « Vérifier les mises à jour » le fait tout de suite.
- Mode économie (Réglages > Système : sur batterie seulement, toujours ou jamais) : les onglets en arrière-plan sont mis en veille au bout d'une minute et libérés au bout de dix, les vidéos prennent un format léger et les pages ne sont plus préparées à l'avance. Une feuille verte dans la barre le signale.
- Thème personnalisable (Réglages > Apparence) : couleur de l'interface au choix, et fond de la page Nouvel onglet (dégradés proposés, ou une image de ton PC).

## 0.3.2 (9 décembre 2026) : Vidéo flottante, mode sombre, capture et lecture

- Vidéo flottante (Alt+P, ou clic droit sur l'onglet) : la vidéo passe dans une petite fenêtre toujours au premier plan, que tu peux déplacer et agrandir, pendant que tu navigues ailleurs. Fermer la petite fenêtre (ou cliquer sur l'onglet ⧉) remet la vidéo dans son onglet, sans l'arrêter. Marche aussi avec les lecteurs intégrés des sites de streaming.
- Mode sombre des sites (Réglages > Apparence : non, comme Windows, toujours) : les sites qui ont un thème sombre le prennent, les autres sont assombris en gardant les couleurs des images et des vidéos. Site par site : panneau du bouclier ou Alt+Maj+D.
- Capture de page (Ctrl+Maj+S, ou clic droit sur l'onglet > Capturer) : toute la page, la partie visible ou une zone tracée à la souris. L'image est enregistrée dans Téléchargements ; l'avis propose de l'ouvrir ou de la copier pour la coller ailleurs.
- Mode lecture des articles (F9 ou le bouton livre) : seulement le texte et les images de l'article, sans pubs ni menus. Taille du texte, police, thème clair, sépia ou sombre et largeur réglables, gardés pour la fois suivante.
- Lecture à voix haute (Ctrl+Maj+U, ou « Écouter » dans le mode lecture) avec la voix de Windows : le paragraphe lu est surligné, pause et reprise. Sur n'importe quelle page, un passage sélectionné est lu à voix haute.
- YouTube : les passages sponsorisés et les rappels « abonne-toi » signalés par la communauté SponsorBlock sont passés tout seuls, avec un bouton « Revenir ». Seule une empreinte partielle de la vidéo est envoyée, pas la vidéo regardée.

## 0.3.1 (9 décembre 2026) : Bibliothèque de scans et mode lecture

- Sur la page d'un chapitre, « + Suivre la série » dans la barre d'adresse : la série entre dans ta bibliothèque (bouton à côté des favoris, Ctrl+Maj+B).
- RustNgo vérifie toutes les 6 heures, discrètement, si de nouveaux chapitres sont sortis, et te prévient : « Nouveau chapitre de … : chapitre 47 », avec « Lire » pour l'ouvrir directement.
- La bibliothèque montre pour chaque série le dernier chapitre lu, le dernier paru, le nombre de nouveaux, et « Lire la suite » ouvre le premier chapitre pas encore lu. Le nombre de chapitres non lus s'affiche aussi sur son bouton.
- Mode lecture (F9 ou le bouton livre dans la barre d'adresse) : plein écran, seulement les pages du chapitre, centrées sur fond sombre, sans pubs ni menus. ← et → passent au chapitre précédent ou suivant, Échap quitte. Le mode reste actif d'un chapitre à l'autre et la traduction des bulles continue de s'afficher.
- La reprise de lecture marche maintenant sur tous les chapitres, même sans la traduction des scans. Sur la page Nouvel onglet, une série suivie avec des chapitres parus affiche « 2 nouveaux » et mène directement au suivant.

## 0.3.0 (9 décembre 2026) : Onglets et confort

- Clic droit sur un onglet : nouvel onglet à droite, actualiser, dupliquer, épingler, couper le son, copier l'adresse, ajouter aux favoris, ouvrir en privé, fermer les autres ou ceux de droite, rouvrir l'onglet fermé.
- Onglets épinglés : réduits à leur icône, toujours à gauche, gardés d'une session à l'autre.
- Groupes d'onglets, comme dans Chrome : un nom, une couleur, un clic sur l'étiquette pour replier ou déplier le groupe, clic droit pour le renommer, changer sa couleur, le dégrouper ou le fermer. Glisser un onglet entre deux onglets d'un groupe l'y fait entrer.
- Onglets sur le côté (Réglages > Onglets et navigation) : la barre d'adresse reste en haut, les onglets passent dans une colonne à gauche.
- Rechercher dans la page (Ctrl+F) : une barre sous la barre d'adresse, avec le nombre de résultats, suivant et précédent (Entrée, Maj+Entrée) et le respect des majuscules.
- Le zoom (Ctrl+molette, Ctrl+plus ou moins) est retenu pour chaque site ; un bouton « 125 % » dans la barre d'adresse le remet à 100 %.
- Gestes de souris : clic droit maintenu et glisser. ← retour, → avancer, ↓ nouvel onglet, ↓→ fermer l'onglet, ↑↓ actualiser, ↑ haut de la page, ↓↑ bas de la page. Un simple clic droit ouvre toujours le menu.
- Mots-clés de recherche : « yt chat » cherche sur YouTube, « w Mâcon » sur Wikipédia, « m » sur Google Maps, « a » sur Amazon, « lbc » sur Leboncoin… Liste modifiable dans les réglages.
- Raccourcis clavier modifiables dans les réglages : « + » puis les touches voulues.
- Recherche dans l'historique par le texte des pages : un mot lu sur une page suffit pour la retrouver, dans le panneau Historique et dans la barre d'adresse. Le texte reste sur le PC, et n'est jamais gardé en navigation privée, sur les messageries, banques, sites administratifs ni pages de connexion.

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
