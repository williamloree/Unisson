# Installer et exploiter un serveur Unisson

## Prérequis

- Linux (x86_64 ou arm64) ou Windows 10/11 / Server 2019+. macOS fonctionne pour des tests.
- 1 cœur et 128 Mo de RAM suffisent pour une communauté de quelques dizaines de personnes
  (voir les [mesures](../performance.md)).
- Un **port UDP** ouvert vers Internet, 9987 par défaut. Il n'y a pas de port TCP.
- Pour un accès depuis l'extérieur derrière une box : une redirection du port UDP vers la machine.

## Linux (systemd)

```bash
# 1. Binaire et utilisateur dédié
sudo install -m 0755 unisson-server /usr/local/bin/
sudo useradd --system --home /var/lib/unisson --shell /usr/sbin/nologin unisson
sudo install -d -o unisson -g unisson -m 0750 /var/lib/unisson
sudo install -d -m 0755 /etc/unisson

# 2. Configuration : données dans /var/lib/unisson
sudo unisson-server --config /etc/unisson/config.toml init --name "Ma communauté"
sudo sed -i 's|^data_dir = .*|data_dir = "/var/lib/unisson"|' /etc/unisson/config.toml
sudo rm -rf /etc/unisson/data
sudo chown -R unisson:unisson /var/lib/unisson

# 3. Premier administrateur
sudo -u unisson unisson-server --config /etc/unisson/config.toml admin create alice

# 4. Service
sudo cp packaging/systemd/unisson-server.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now unisson-server

# 5. Pare-feu (ufw ou firewalld)
sudo ufw allow 9987/udp
# sudo firewall-cmd --permanent --add-port=9987/udp && sudo firewall-cmd --reload
```

Contrôle :

```bash
sudo -u unisson unisson-server --config /etc/unisson/config.toml status   # code 0 si en marche
sudo -u unisson unisson-server --config /etc/unisson/config.toml logs -f
journalctl -u unisson-server -f
```

Pour éviter de répéter `--config`, exportez `UNISSON_CONFIG=/etc/unisson/config.toml`.

## Windows

```powershell
mkdir C:\Unisson; cd C:\Unisson
.\unisson-server.exe init --name "Ma communauté"
.\unisson-server.exe admin create alice
New-NetFirewallRule -DisplayName "Unisson" -Direction Inbound -Protocol UDP -LocalPort 9987 -Action Allow
.\unisson-server.exe start
```

Pour un démarrage automatique, utilisez un gestionnaire de services comme
[WinSW](https://github.com/winsw/winsw) ou NSSM, avec la commande
`unisson-server.exe --config C:\Unisson\config.toml start`. Une intégration native au
gestionnaire de services Windows est prévue dans la [feuille de route](../../ROADMAP.md).

## Configuration

`config.toml` est commenté. Après chaque modification, lancez `unisson-server check-config`. Les
principales options sont :

| Option | Défaut | Rôle |
|---|---|---|
| `server.bind` | `0.0.0.0:9987` | Adresse et port UDP. Utilisez `[::]:9987` pour l'IPv6 |
| `server.data_dir` | `data` | Base, images, certificat, journaux, état |
| `auth.allow_registration` | `true` | Création automatique de compte à la première connexion |
| `auth.registration_password` | vide | Mot de passe exigé pour s'inscrire (recommandé pour un serveur public) |
| `auth.default_role` | `member` | Rôle attribué aux comptes créés par inscription |
| `voice.max_bitrate` | `64000` | Débit Opus maximal accepté |
| `media.images` | `true` | Envoi d'images dans les salons textuels |
| `media.max_upload_mb` | `8` | Taille maximale d'une image |
| `limits.*` | — | Protections contre les abus (voir le fichier) |
| `tls.cert` / `tls.key` | vides | Certificat propre (par exemple Let's Encrypt) au lieu du certificat auto-signé |
| `log.level` / `log.rotation` | `info` / `daily` | Journaux (`data/logs`, 14 fichiers conservés) |

Ces variables d'environnement priment sur le fichier : `UNISSON_BIND`, `UNISSON_SERVER_NAME`,
`UNISSON_DATA_DIR`, `UNISSON_LOG_LEVEL`, `UNISSON_MAX_CLIENTS`, `UNISSON_ALLOW_REGISTRATION`,
`UNISSON_REGISTRATION_PASSWORD`. Pour un diagnostic ponctuel, `RUST_LOG` prime sur `log.level`.

## Comptes, rôles et salons

```bash
unisson-server user list
unisson-server user set-role bob admin          # guest, member, admin
unisson-server user reset-password bob          # génère un mot de passe et révoque les sessions
unisson-server user delete bob
unisson-server channel list
unisson-server channel create "Raid" --join-role member --speak-role member
unisson-server channel create annonces --kind text --speak-role admin   # lecture pour tous, écriture admin
unisson-server channel delete Raid
```

Les salons créés ou supprimés avec la CLI pendant que le serveur tourne ne sont visibles qu'après
un redémarrage. Les administrateurs peuvent aussi les gérer en direct depuis le client.

## Sauvegarde et restauration

```bash
unisson-server backup                    # crée backups/unisson-AAAAMMJJ-HHMMSS/
unisson-server backup --out /mnt/sauvegardes/unisson-$(date +%F)
```

La sauvegarde peut être faite serveur en marche, grâce à l'API de sauvegarde de SQLite. Elle
contient la base (comptes, salons, messages), les images, `config.toml` et le certificat.
**`key.pem` est la clé privée du serveur : stockez la sauvegarde en lieu sûr.**

```bash
systemctl stop unisson-server
unisson-server restore /mnt/sauvegardes/unisson-2026-12-17 --yes   # --with-config pour la configuration
systemctl start unisson-server
```

Les données remplacées sont conservées à côté des originaux, sous le nom `*.pre-restore-<horodatage>`.

## Mise à jour et retour arrière

1. `unisson-server backup` ;
2. arrêtez le service, remplacez le binaire en gardant l'ancien (`unisson-server.old`) ;
3. démarrez le service. Les migrations de base sont automatiques.

Pour revenir en arrière, restaurez l'ancien binaire **et** la sauvegarde. Une base migrée vers un
schéma plus récent est refusée par une version plus ancienne, avec un message explicite.

## Certificat

Par défaut, `init` génère un certificat auto-signé, et les clients épinglent son empreinte à la
première connexion. Communiquez cette empreinte à vos membres par un autre canal :

```bash
unisson-server fingerprint
```

Si vous changez de certificat (nouveau `data/tls`, Let's Encrypt), les clients afficheront un
avertissement « certificat changé ». Prévenez-les. Pour un certificat Let's Encrypt, renseignez
`tls.cert` (fullchain) et `tls.key`, puis redémarrez après chaque renouvellement.

## Supervision

- `unisson-server status --json` renvoie `running`, `responsive`, le nombre de clients, etc. Le
  code de sortie vaut 0 si le serveur tourne et répond, 3 sinon.
- `data/run/status.json` est réécrit toutes les 5 s, ce qui permet de détecter un processus figé.
- Les journaux ne contiennent ni mot de passe, ni jeton, ni contenu des messages.

## Dépannage

| Symptôme | Piste |
|---|---|
| « le serveur ne répond pas » côté client | Port UDP fermé ou non redirigé ; vérifier `bind` et le pare-feu |
| « un autre serveur utilise déjà le dossier de données » | Une instance tourne déjà (`status`) |
| « Certificat du serveur inconnu » | Normal à la première connexion : comparer avec `fingerprint` |
| Connexions refusées « trop de tentatives » | `limits.auth_failures_per_minute` atteint pour cette IP ; attendre une minute |
| Images refusées | Format non pris en charge (PNG, JPEG, GIF, WebP) ou taille supérieure à `media.max_upload_mb` |
