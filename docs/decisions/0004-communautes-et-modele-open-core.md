# ADR 0004 — Une communauté par serveur, modèle « open core » et hébergement payant

- **Statut :** proposé (orientation produit, à valider)
- **Date :** 2026-12-17

## Contexte

Le produit doit permettre à chacun de créer sa propre communauté, à la manière de Discord :
salons vocaux et textuels, images, rôles, modération. Deux usages coexistent :

1. **Auto-hébergement gratuit** : la personne installe le serveur open source et administre
   elle-même sa communauté.
2. **Hébergement géré payant** : la communauté tourne sur l'infrastructure de l'éditeur ;
   installation, mises à jour, sauvegardes et disponibilité sont pris en charge.

Ce modèle, dit *open core* (logiciel libre et offre commerciale gérée), est celui de Mattermost,
Element/Matrix, Rocket.Chat ou GitLab.

## Décision

### Une communauté = une instance

- **Une instance du serveur porte exactement une communauté** : nom, message d'accueil, membres,
  rôles, salons vocaux et textuels, images, et ses propres administrateurs. C'est déjà le cas
  dans le MVP.
- L'hébergement géré fait tourner **une instance isolée par communauté cliente**, avec le même
  binaire open source : un conteneur et un volume par communauté. Les données des clients restent
  séparées, une panne reste confinée, et la migration est triviale dans les deux sens :
  `unisson-server backup` puis `restore` permet de quitter l'offre payante ou d'y entrer.
- Le client desktop se connecte indifféremment à un serveur auto-hébergé ou géré.

### Ce qui reste open source (Apache 2.0)

Le serveur, le client, le protocole, la CLI et la documentation. Toute fonctionnalité utile à
une communauté auto-hébergée doit y figurer : on ne bride pas la version libre.

### Ce qui peut être propriétaire (dépôt séparé)

Le **plan de contrôle** de l'offre gérée :
- création et suppression d'instances, choix de la région ;
- facturation et abonnements ;
- domaines personnalisés et certificats publics automatiques ;
- sauvegardes externalisées, supervision, mises à jour orchestrées ;
- console d'administration web pour les communautés hébergées ;
- éventuellement, des offres « entreprise » : SSO/SAML, conservation légale, audit.

La licence Apache 2.0 autorise ce montage sans obligation de publier le code propriétaire.

### Points d'extension à prévoir dans le cœur open source

Ils restent génériques et utiles aussi à l'auto-hébergement :
- une API d'administration locale, pour piloter une instance sans la redémarrer ;
- des métriques (format Prometheus) et une vérification de santé réseau ;
- des quotas configurables (stockage d'images, nombre de membres, salons) ;
- l'import et l'export d'une communauté (la sauvegarde existe déjà) ;
- un annuaire public **optionnel** des communautés, auquel une instance peut s'inscrire.

## Points à trancher avant une diffusion publique

- **Nom et marque** : vérifier la disponibilité de « Unisson » (marque, domaine) et déposer le nom
  retenu. La marque protège l'offre commerciale, contrairement au code.
- **Contributions** : DCO (certification de l'origine, légère) ou CLA (nécessaire seulement pour
  pouvoir relicencier plus tard). Avec Apache 2.0 et un plan de contrôle séparé, un DCO suffit.
- **Comptes** : l'offre gérée voudra probablement un compte unique pour plusieurs communautés.
  Cela demanderait une fédération d'identité (OIDC) dans le serveur, optionnelle et désactivée par
  défaut en auto-hébergement.
- **Modération et conformité** : une offre hébergée implique des obligations légales (signalement
  de contenus illicites, RGPD, DSA). Il faudra des outils de modération dans le cœur et des
  procédures côté éditeur.
