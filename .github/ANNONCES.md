# Annonces automatiques des nouvelles versions

À chaque version publiée, GitHub compile RustNgo, joint `RustNgo.exe` à la version, puis lance
`.github/scripts/annonce.py` qui :

1. lit les nouveautés dans `CHANGELOG.md` (toutes celles depuis la version publiée précédente) ;
2. écrit les textes d'annonce et les joint à la version dans `annonces.md` (aussi visibles dans
   l'onglet « Actions », résumé de l'exécution) ;
3. publie sur chaque réseau configuré ci-dessous. Un réseau sans secret est simplement ignoré.

Une version n'est annoncée qu'une fois (la présence de `annonces.md` sur la version sert de repère),
et jamais les versions marquées « pre-release ».

## Configurer un réseau

Les clés se rangent dans le dépôt : **Settings > Secrets and variables > Actions > New repository
secret**. Elles ne sont jamais écrites dans le code ni visibles dans les journaux.

| Réseau | Secrets | Où les obtenir |
| --- | --- | --- |
| Discord | `DISCORD_WEBHOOK_URL` | Paramètres du serveur > Intégrations > Webhooks > Nouveau webhook, choisir le salon, « Copier l'URL du webhook » |
| Telegram | `TELEGRAM_BOT_TOKEN`, `TELEGRAM_CHAT_ID` | Créer un bot avec @BotFather (`/newbot`) ; l'ajouter comme administrateur de la chaîne ; l'identifiant est `@nom_de_la_chaine` |
| Bluesky | `BLUESKY_HANDLE`, `BLUESKY_APP_PASSWORD` | Paramètres > Confidentialité et sécurité > Mots de passe d'application (jamais le vrai mot de passe du compte) |
| Mastodon | `MASTODON_INSTANCE`, `MASTODON_TOKEN` | Préférences > Développement > Nouvelle application, droit `write:statuses` ; l'instance est par exemple `mastodon.social` |

## À publier à la main

`annonces.md` contient aussi des textes prêts à copier pour :

- **Reddit** : la plupart des communautés interdisent les publications automatiques et limitent
  l'autopromotion ; mieux vaut publier soi-même, en lisant les règles de chaque communauté.
- **X** : publier par programme demande un compte développeur X.
- **YouTube** : l'onglet Communauté n'a pas d'accès par programme.

## Essayer sans rien publier

Onglet **Actions > Annonce > Run workflow** : laisser « Essai » coché pour voir les textes d'une
version sans les publier. Décocher « Essai » et cocher « Annoncer même si… » pour réannoncer.
