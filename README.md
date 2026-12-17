<p align="center">
  <img src="apps/desktop/src-tauri/icons/128x128@2x.png" alt="" width="96">
</p>

<h1 align="center">Unisson</h1>

<p align="center">
  <b>Voix, salons textuels et communautés — open source, auto-hébergeable, pensé pour le jeu.</b><br>
  L'alternative libre qui fait parler votre équipe d'une seule voix.
</p>

<p align="center">
  <a href="https://github.com/williamloree/Unisson/releases/latest"><img src="https://img.shields.io/github/v/release/williamloree/Unisson?style=flat-square&color=3ee6a8&label=version&include_prereleases" alt="Version"></a>
  <a href="https://github.com/williamloree/Unisson/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/williamloree/Unisson/ci.yml?branch=main&style=flat-square&label=CI" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-Apache%202.0-33c3d6?style=flat-square" alt="Licence Apache 2.0"></a>
  <img src="https://img.shields.io/badge/Rust-000000?style=flat-square&logo=rust&logoColor=white" alt="Rust">
  <img src="https://img.shields.io/badge/Tauri%202-24C8D8?style=flat-square&logo=tauri&logoColor=white" alt="Tauri 2">
  <img src="https://img.shields.io/badge/Svelte%205-FF3E00?style=flat-square&logo=svelte&logoColor=white" alt="Svelte 5">
  <img src="https://img.shields.io/badge/voix-Opus%2048%20kHz-7c3aed?style=flat-square" alt="Opus">
  <img src="https://img.shields.io/badge/transport-QUIC%20%2B%20TLS%201.3-2156d9?style=flat-square" alt="QUIC + TLS 1.3">
  <br>
  <img src="https://img.shields.io/badge/Windows-0078D4?style=flat-square&logo=windows&logoColor=white" alt="Windows">
  <img src="https://img.shields.io/badge/macOS-000000?style=flat-square&logo=apple&logoColor=white" alt="macOS">
  <img src="https://img.shields.io/badge/Linux-FCC624?style=flat-square&logo=linux&logoColor=black" alt="Linux">
</p>

<p align="center">
  Créé par <a href="https://github.com/williamloree">William Loree</a>
</p>

<p align="center">
  <img src="docs/captures/chat.png" alt="Unisson : un salon textuel avec images, la liste des salons vocaux et les participants en train de parler" width="860">
</p>

<p align="center">
  <a href="#installation">Installation</a> ·
  <a href="#ce-que-vous-voyez">Ce que vous voyez</a> ·
  <a href="#la-voix">La voix</a> ·
  <a href="#salons-textuels-et-images">Texte & images</a> ·
  <a href="#votre-communauté">Communauté</a> ·
  <a href="#administrer-un-serveur">Administration</a> ·
  <a href="#sous-le-capot">Sous le capot</a>
</p>

> [!NOTE]
> **Version 0.1 (MVP).** La voix, le texte, le serveur et le client fonctionnent et sont couverts par
> des tests de bout en bout. Le projet n'a pas encore été audité : lisez [SECURITY.md](SECURITY.md)
> avant d'ouvrir un serveur au public.

## Pourquoi Unisson

Discord, c'est pratique, mais vos conversations vivent chez quelqu'un d'autre. TeamSpeak et Mumble
sont légers, mais austères et sans vraie vie communautaire. **Unisson réunit les deux** :

- 🎙️ **La voix d'abord** : Opus 48 kHz, correction d'erreurs, tampon de gigue adaptatif, réduction de
  bruit RNNoise, push-to-talk global qui ne bloque pas la touche dans le jeu.
- 💬 **Une vraie communauté** : salons textuels avec historique et images, rôles, salons privés,
  modération.
- 🏠 **Chez vous** : un exécutable, un fichier de configuration, une base SQLite. Aucun compte central,
  aucun service tiers.
- 🪶 **Léger** : ≈ 12 Mo de RAM pour le serveur au repos, ≈ 30 Mo avec 200 personnes connectées.
- 🔒 **Chiffré** : QUIC + TLS 1.3 pour tout, certificat épinglé à la première connexion (comme SSH).

## Installation

Les binaires précompilés (installeurs Windows, macOS, Linux) arriveront avec la première release.
En attendant, Unisson se compile en quelques minutes — voir [Compiler](#compiler-depuis-les-sources).

### Héberger un serveur

```bash
unisson-server init --name "Ma guilde"   # configuration, base de données, certificat
unisson-server admin create alice        # premier administrateur (mot de passe affiché une fois)
unisson-server start                     # Ctrl+C pour arrêter proprement
```

Ouvrez le **port UDP 9987**, puis donnez à vos membres l'adresse du serveur et son empreinte
(`unisson-server fingerprint`). Service systemd, Windows, sauvegardes, mises à jour :
[guide d'installation](docs/installation/server.md).

### Rejoindre un serveur

| Étape | Ce qu'il faut faire |
|---|---|
| 1. Ajouter le serveur | Bouton **+** à gauche : adresse (`vocal.exemple.fr` ou `ip:port`) et votre pseudo |
| 2. Se connecter | Première fois ? Choisissez un mot de passe : le compte est créé si le serveur l'autorise |
| 3. Vérifier le certificat | Comparez l'empreinte affichée avec celle de l'administrateur, puis acceptez |
| 4. Régler le micro | ⚙ → Audio : périphériques, activation vocale ou push-to-talk, test du micro |

Ensuite, Unisson se reconnecte tout seul au lancement et vous ramène dans votre dernier salon.

**Mises à jour** : Unisson vérifie les nouvelles versions au lancement puis toutes les 6 heures, et
propose « Mettre à jour » dans un bandeau. Les paquets sont signés et vérifiés avant installation.
Côté mainteneurs, une version se publie en une commande : voir [docs/releasing.md](docs/releasing.md).

## Ce que vous voyez

| À l'écran | Signification |
|---|---|
| Anneau vert autour d'un avatar | La personne parle en ce moment |
| 🎙️ barré rouge / 🎧 barré rouge | Micro coupé / casque coupé (n'entend plus rien) |
| Bouclier à côté d'un pseudo | Administrateur du serveur |
| Point vert sur un salon textuel | Nouveaux messages non lus |
| Cadenas sur un salon | Salon réservé à un rôle supérieur au vôtre |
| Pastille verte / orange sur un serveur | Connecté / connexion ou reconnexion en cours |
| `24 ms` sous le nom du serveur | Temps aller-retour avec le serveur |

<details>
<summary><b>Thème clair</b></summary>
<br>
<p align="center"><img src="docs/captures/light.png" alt="Salon vocal en thème clair" width="760"></p>
</details>

## La voix

<img align="right" src="docs/captures/compact.png" alt="Unisson en fenêtre réduite, à côté d'un jeu" width="230">

| Fonction | Détail |
|---|---|
| Codec | Opus mono 48 kHz, 24 à 64 kbit/s, trames de 20 ms |
| Pertes réseau | FEC Opus + masquage, tampon de gigue adaptatif (40 à 240 ms) |
| Bruit | Réduction de bruit RNNoise, activable |
| Émission | Activation vocale (seuil réglable avec vumètre) ou push-to-talk |
| Push-to-talk | Touche clavier ou bouton latéral de souris, global, sans bloquer le jeu |
| Volume | Réglage et coupure **par personne**, mémorisés |
| Test | « Tester le micro » : vous vous entendez avec les réglages actuels |
| Fenêtre réduite | Sous 760 px de large, seule la liste des salons reste : idéal à côté du jeu |

Le serveur relaie l'audio sans le décoder : son coût reste constant, et chaque client mixe
lui-même les voix, ce qui permet les volumes individuels.

<br clear="right">

<details>
<summary><b>Réglages audio</b></summary>
<br>
<p align="center"><img src="docs/captures/settings.png" alt="Réglages audio : périphériques, mode d'émission, seuil avec vumètre" width="760"></p>
</details>

## Salons textuels et images

| Fonction | Détail |
|---|---|
| Historique | Conservé sur le serveur, chargé par pages au défilement |
| Images | Bouton 🖼, **Ctrl+V** ou glisser-déposer — PNG, JPEG, GIF, WebP (8 Mo par défaut) |
| Visionneuse | Clic sur une image pour l'agrandir |
| Suppression | Par l'auteur ou un administrateur (l'image est effacée du serveur) |
| Non-lus | Point vert sur les salons ayant de nouveaux messages |
| Lecture seule | Salon « annonces » où seuls les admins écrivent |

Le format des images est vérifié d'après leur contenu, et seules les personnes ayant accès au salon
peuvent les télécharger.

<p align="center"><img src="docs/captures/voice.png" alt="Salon vocal : Nadia parle, anneau vert autour de son avatar" width="760"></p>

## Votre communauté

**Un serveur = une communauté.** Son nom, son message d'accueil, ses membres, ses rôles, ses salons et
son historique lui appartiennent — et donc à vous.

| Rôle | Peut |
|---|---|
| Invité | Rejoindre et lire les salons ouverts aux invités |
| Membre | Parler et écrire dans les salons ouverts aux membres |
| Admin | Créer / supprimer des salons, supprimer des messages, expulser |

Chaque salon définit un rôle minimal pour **y accéder** et un autre pour **y parler ou écrire**.
L'inscription peut être libre, protégée par un mot de passe, ou fermée.

> **Auto-hébergé ou hébergé pour vous.** Le serveur est et restera open source. Une offre d'hébergement
> géré (une instance isolée par communauté, migrable dans les deux sens avec `backup`/`restore`)
> pourra s'y ajouter : voir [ADR 0004](docs/decisions/0004-communautes-et-modele-open-core.md).

## Administrer un serveur

| Commande | Rôle |
|---|---|
| `unisson-server init` | Crée configuration, base et certificat |
| `unisson-server start` | Démarre au premier plan (arrêt propre sur Ctrl+C / SIGTERM) |
| `unisson-server status [--json]` | État, connectés, empreinte — code 0 si en marche |
| `unisson-server check-config` | Valide la configuration sans démarrer |
| `unisson-server logs [-n 100] [-f]` | Journaux (rotation quotidienne) |
| `unisson-server backup` / `restore <dossier>` | Sauvegarde à chaud / restauration |
| `unisson-server admin create <nom>` | Premier administrateur |
| `unisson-server user list \| set-role \| reset-password \| delete` | Comptes |
| `unisson-server channel list \| create [--kind text] \| delete` | Salons |
| `unisson-server fingerprint` | Empreinte du certificat à communiquer |

<details>
<summary><b>Configuration et protections</b></summary>
<br>

`config.toml` est commenté ; les variables `UNISSON_*` priment sur le fichier.

| Section | Exemples |
|---|---|
| `[server]` | nom, adresse d'écoute, message d'accueil, nombre maximal de clients |
| `[auth]` | inscription libre / avec mot de passe / fermée, rôle par défaut, durée des sessions |
| `[voice]` | débit Opus maximal |
| `[media]` | images autorisées, taille maximale, envois par minute |
| `[limits]` | connexions par IP, échecs d'authentification, débit des messages et de la voix |
| `[tls]` | certificat propre (Let's Encrypt…) à la place de l'auto-signé |
| `[log]` | niveau, dossier, rotation |

</details>

## Raccourcis

| Raccourci | Action |
|---|---|
| Touche de push-to-talk (défaut **V**) | Parler, même quand Unisson est en arrière-plan |
| **Entrée** / **Maj+Entrée** | Envoyer le message / aller à la ligne |
| **Ctrl+V** dans la zone de saisie | Joindre l'image du presse-papiers |
| **Échap** | Fermer une fenêtre, une fiche ou la visionneuse |
| Clic sur un participant | Volume local, coupure, expulsion (admin) |

## Sous le capot

| Brique | Choix |
|---|---|
| Langage | Rust (serveur, CLI, cœur du client), TypeScript + Svelte 5 (interface) |
| Desktop | Tauri 2 : cœur natif, interface web légère |
| Transport | QUIC (`quinn`) : flux fiables pour le contrôle et les images, datagrammes pour la voix |
| Audio | `cpal`, Opus (libopus), RNNoise (`nnnoiseless`) |
| Données | SQLite (WAL), images sur disque |
| Sécurité | rustls (TLS 1.3), Argon2id, jetons hachés |

<details>
<summary><b>Organisation du dépôt</b></summary>
<br>

| Dossier | Contenu |
|---|---|
| `apps/desktop/` | Client Tauri (`src-tauri` : cœur Rust · `src` : interface Svelte) |
| `crates/protocol/` | Messages de contrôle, paquets voix, validations partagées |
| `crates/config/` | Configuration du serveur (TOML + variables d'environnement) |
| `crates/audio/` | Opus, gigue, mixage, débruitage, périphériques |
| `crates/client/` | Connexion QUIC, épinglage du certificat, état côté client |
| `crates/server/` | Sessions, salons, permissions, relais, messages, images, SQLite |
| `services/unisson-server/` | Exécutable serveur + CLI d'administration |
| `tools/unisson-probe/` | Client en ligne de commande : test de voix, messages, banc de charge |
| `docs/` | [Architecture](docs/architecture/overview.md), [protocole](docs/architecture/protocol.md), [installation](docs/installation/server.md), [performances](docs/performance.md), [décisions](docs/decisions/) |

</details>

<details>
<summary><b>Performances mesurées</b></summary>
<br>

Machine de développement (i5-1335U, Windows 11), clients synthétiques sur la même machine, build release.

| Scénario | Perte | Latence p99 | RAM serveur |
|---|---|---|---|
| 20 clients, 2 salons | 0 % | 3,8 ms | 21 Mo |
| 100 clients, 10 salons, 2 orateurs/salon | 0 % | 7,4 ms | 24 Mo |
| 200 clients, 4 salons | 0 % | 9,9 ms | 31 Mo |

Méthode, limites et mesures du client : [docs/performance.md](docs/performance.md).

</details>

### Compiler depuis les sources

Prérequis : **Rust 1.89+**, **Node.js 20+**, **CMake** (pour libopus) ; sous Linux, `libasound2-dev`,
`libx11-dev libxi-dev libxtst-dev` et les [dépendances de Tauri](https://v2.tauri.app/start/prerequisites/).

```bash
cargo build --release -p unisson-server   # → target/release/unisson-server
cargo test --workspace                    # tests unitaires et de bout en bout

cd apps/desktop
npm install
npm run tauri dev                         # client en développement
npm run tauri build                       # installeurs
```

## Feuille de route

Prochaines étapes : installeurs signés et mises à jour automatiques, réponses / réactions / mentions,
invitations, messages privés, modération avancée — puis partage d'écran et mobile.
Le détail est dans [ROADMAP.md](ROADMAP.md) et l'historique dans [CHANGELOG.md](CHANGELOG.md).

## Contribuer

Les retours d'usage comptent autant que le code : qualité de la voix, installation, ergonomie.
Lisez [CONTRIBUTING.md](CONTRIBUTING.md), ouvrez un ticket, proposez une PR. Merci de respecter le
[code de conduite](CODE_OF_CONDUCT.md). Faille de sécurité : [SECURITY.md](SECURITY.md).

## Licence

[Apache License 2.0](LICENSE) — composants tiers listés dans [docs/third-party.md](docs/third-party.md).
