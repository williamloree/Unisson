<div align="center">

<img src="apps/desktop/logo.svg" alt="Unisson" width="96">

# Unisson

**Communication vocale et communautaire open source pour joueurs, équipes et communautés.**<br>
Faible latence, serveur auto-hébergeable, client léger. Sous licence Apache 2.0.

</div>

> **État : MVP (version 0.1.0).** La voix, le serveur, la CLI d'administration et le client
> desktop fonctionnent et sont testés. Le projet n'a pas encore été audité : ne l'exposez pas
> à des inconnus sans avoir lu [SECURITY.md](SECURITY.md).

## Pourquoi Unisson

- **La voix d'abord.** Opus 48 kHz, tampon de gigue adaptatif, correction d'erreurs (FEC) et
  masquage des pertes, réduction de bruit RNNoise, activation vocale ou push-to-talk.
- **Léger.** Le serveur occupe environ 12 Mo au repos et 30 Mo avec 200 clients connectés. Le
  client repose sur un cœur Rust natif et une interface Svelte affichée par Tauri.
- **Votre communauté.** Chaque serveur est une communauté indépendante : salons vocaux et
  textuels, images, rôles, modération, administrés par vous.
- **Chez vous.** Un seul exécutable, une base SQLite, un fichier de configuration. Aucun service
  centralisé n'est nécessaire. Une offre d'hébergement géré pourra venir s'y ajouter
  ([ADR 0004](docs/decisions/0004-communautes-et-modele-open-core.md)).
- **Chiffré.** QUIC et TLS 1.3 de bout en bout entre client et serveur. Le certificat est épinglé
  à la première connexion, comme avec SSH.

## Démarrage rapide

### Serveur

```bash
unisson-server init                 # configuration, base de données, certificat
unisson-server admin create alice   # premier administrateur (mot de passe affiché une fois)
unisson-server start                # au premier plan ; Ctrl+C pour arrêter proprement
```

Ouvrez ensuite le **port UDP 9987** de votre pare-feu, puis communiquez l'empreinte du
certificat à vos utilisateurs avec `unisson-server fingerprint`.

Les autres commandes sont décrites par `unisson-server --help` : `status`, `check-config`,
`logs -f`, `backup`, `restore`, `user …` et `channel …`. Le guide complet
(service systemd, Windows, mises à jour, sauvegardes) se trouve dans
[docs/installation/server.md](docs/installation/server.md).

### Client

1. Lancez Unisson, puis cliquez sur **+** et saisissez l'adresse du serveur et votre nom.
2. À la première connexion, choisissez un mot de passe : le compte est créé si le serveur
   autorise les inscriptions.
3. Vérifiez l'empreinte du certificat avec l'administrateur, puis acceptez-la.
4. Rejoignez un salon. Le réglage du micro, du push-to-talk et du seuil d'activation se trouve
   dans ⚙.

## Fonctionnalités du MVP

| Domaine | Contenu |
|---|---|
| Voix | Opus mono 48 kHz (24 à 64 kbit/s), FEC, PLC, tampon de gigue adaptatif, débruitage RNNoise, limiteur |
| Émission | Activation vocale à seuil réglable, avec indicateur de niveau ; push-to-talk global au clavier ou à la souris (boutons latéraux), qui ne bloque pas la touche pour le jeu |
| Client | Salons et participants, indicateur de parole, micro et casque coupés, volume et coupure par personne (mémorisés), choix des périphériques, test du micro, reconnexion automatique, retour au dernier salon, thèmes sombre et clair, taille du texte, mode fenêtre réduite |
| Discussion | Salons textuels avec historique persistant, images (bouton, coller, glisser-déposer ; PNG, JPEG, GIF, WebP), visionneuse, suppression par l'auteur ou un admin, indicateur de non-lus, salons en lecture seule (annonces) |
| Serveur | Salons vocaux et textuels persistants, rôles (invité, membre, admin), droits d'accès et de parole/écriture par salon, création et suppression de salons, expulsion, inscription ouverte ou protégée par mot de passe, jetons « rester connecté » |
| Sécurité | TLS 1.3 (QUIC), épinglage du certificat, Argon2id, jetons stockés hachés, limites anti-abus (connexions par IP, échecs d'authentification, débit des messages et de la voix) |
| Exploitation | CLI d'administration, journaux avec rotation, fichier d'état, verrou d'instance, sauvegarde à chaud et restauration |

Pas encore disponibles (voir la [feuille de route](ROADMAP.md)) : réponses, réactions et
mentions, messages privés, invitations, vidéo et partage d'écran, mobile, plugins.

## Compiler depuis les sources

Prérequis :
- **Rust** 1.89 ou plus récent ;
- **Node.js** 20 ou plus récent (client) ;
- **CMake**, utilisé pour compiler libopus ;
- sous Linux, les en-têtes ALSA (`libasound2-dev`), X11 (`libx11-dev libxi-dev libxtst-dev`) et les
  [dépendances de Tauri](https://v2.tauri.app/start/prerequisites/).

```bash
cargo build --release -p unisson-server     # target/release/unisson-server
cargo test --workspace                      # tests unitaires et de bout en bout

cd apps/desktop
npm install
npm run tauri dev                           # client en développement
npm run tauri build                         # installeurs (MSI/NSIS, DMG, AppImage/deb)
```

> Windows : si CMake n'est pas dans le `PATH`, celui des Build Tools de Visual Studio convient,
> par exemple
> `set CMAKE=C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe`.

## Organisation du dépôt

```text
apps/desktop/            Client Tauri 2 (src-tauri : cœur Rust ; src : interface Svelte 5)
crates/protocol/         Messages de contrôle, paquets voix, validations partagées
crates/config/           Configuration du serveur (TOML + variables d'environnement)
crates/audio/            Opus, gigue, mixage, débruitage, périphériques (cpal)
crates/client/           Connexion QUIC, épinglage TLS, modèle d'état côté client
crates/server/           Sessions, salons, permissions, relais, SQLite
services/unisson-server/ Exécutable serveur + CLI d'administration
tools/unisson-probe/     Client en ligne de commande : test de voix, envoi de messages, banc de charge
docs/                    Architecture, protocole, installation, décisions, performances
```

## Documentation

- [Architecture](docs/architecture/overview.md) et [protocole](docs/architecture/protocol.md)
- [Installation et exploitation du serveur](docs/installation/server.md)
- [Mesures de performance](docs/performance.md)
- [Décisions techniques](docs/decisions/)
- [Contribuer](CONTRIBUTING.md) · [Sécurité](SECURITY.md) · [Feuille de route](ROADMAP.md) · [Licences tierces](docs/third-party.md)

## Licence

[Apache License 2.0](LICENSE).
