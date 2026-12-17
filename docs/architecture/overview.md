# Architecture

## Vue d'ensemble

```text
 Client desktop (Tauri)                                   Serveur
┌───────────────────────────────┐                ┌──────────────────────────────┐
│ Interface Svelte 5            │                │ unisson-server (CLI + start) │
│   ▲ événements  │ commandes   │                │                              │
│   │ state/activity/notice     │                │  sessions, salons, rôles     │
│ Cœur Rust (src-tauri)         │   QUIC / UDP   │  ┌────────────┐  ┌────────┐  │
│   App : session, réglages ────┼── contrôle ───►│  │ état (RAM) │◄─┤ SQLite │  │
│   unisson-client              │   (flux fiable)│  └────────────┘  └────────┘  │
│   unisson-audio ──────────────┼── voix ───────►│  relais : un datagramme reçu │
│     capture → Opus            │   (datagrammes)│  → N datagrammes, sans       │
│     gigue → décodage → mix    │◄───────────────┼─ décodage                    │
│   push-to-talk (device_query) │                │                              │
└───────────────────────────────┘                └──────────────────────────────┘
```

Le serveur **relaie** les paquets Opus sans les décoder (modèle de Mumble) : son coût par paquet
reste constant, et le mixage se fait chez chaque client, ce qui permet un volume par personne.
Le P2P est volontairement exclu du MVP (voir [ADR 0001](../decisions/0001-transport-quic.md)).

## Crates

| Crate | Rôle | Dépend de |
|---|---|---|
| `unisson-protocol` | Types des messages, encodage des trames et des paquets voix, constantes (48 kHz, 20 ms), validations | — |
| `unisson-config` | `ServerConfig` : TOML, valeurs par défaut, variables `UNISSON_*`, validation | protocol |
| `unisson-server-core` | Boucle QUIC, authentification, permissions, relais, base SQLite, TLS, limiteurs, fichier d'état | protocol, config |
| `unisson-client` | Connexion, vérification du certificat par épinglage, flux d'événements, `ServerView` | protocol |
| `unisson-audio` | Codec, tampon de gigue, mixeur, DSP, rééchantillonnage, moteur temps réel `cpal` | protocol |
| `unisson-server` (bin) | CLI : `init`, `start`, `status`, `admin`, `user`, `channel`, `logs`, `backup`, `restore` | server-core |
| `unisson-probe` (bin) | Client sans interface : `talk`, `listen`, `bench` | client, audio |
| `unisson-desktop` | Application Tauri : état de session, commandes, push-to-talk | client, audio |

## Chemin de la voix

**Émission** (thread `unisson-capture`) :
1. Le rappel `cpal` convertit le flux en mono f32 puis l'envoie dans une file bornée (il ne bloque jamais).
2. Le flux est rééchantillonné vers 48 kHz, découpé en trames de 20 ms (960 échantillons), puis traité :
   gain, débruitage RNNoise si activé, mesure du niveau.
3. Une porte décide s'il faut émettre : activation vocale (seuil, avec un maintien de 300 ms) ou
   push-to-talk. L'émission est bloquée si le micro est coupé, si le casque est coupé ou si l'on
   n'est pas dans un salon où l'on peut parler.
4. La trame est encodée en Opus (VBR, FEC intégrée), envoyée en datagramme QUIC, et la dernière
   trame d'une prise de parole est marquée `end`.

**Réception** :
1. Le datagramme est remis à un `JitterBuffer` propre à chaque interlocuteur.
2. Le rappel de sortie `cpal`, cadencé par l'horloge de la carte son, demande une trame au mixeur
   toutes les 20 ms. Chaque tampon rend alors soit le paquet attendu, soit une reconstruction par
   FEC à partir du paquet suivant, soit une trame masquée (PLC), soit du silence.
3. Les trames décodées sont pondérées par le volume local, additionnées, passées dans un limiteur
   doux, puis rééchantillonnées vers la fréquence du périphérique.

Le tampon de gigue démarre avec 3 trames (60 ms). Sa profondeur augmente à chaque paquet en
retard ou famine, jusqu'à 12 trames, et diminue d'un cran après 10 s de stabilité, sans
descendre sous 2 trames. Une dérive d'horloge est compensée en sautant une trame quand le tampon
dépasse sa cible de plus de 3 trames.

**Latence de bout en bout estimée** (hors réseau) : 20 ms de trame, 0 à 10 ms d'attente dans la
file de capture, 40 à 60 ms de tampon de gigue et 10 à 20 ms de tampons de la carte son, soit
environ 70 à 110 ms. Elle reste à mesurer précisément au casque ; voir
[performance.md](../performance.md).

## Serveur

- **Une tâche par connexion** pour le contrôle, plus une tâche de lecture des datagrammes. La
  lecture du flux de contrôle tourne dans sa propre tâche, car `read_frame` ne peut pas être
  annulé dans un `select!` sans perdre de données.
- **Un état partagé** (`parking_lot::Mutex`) : sessions, salons et droits de parole précalculés.
  Le verrou n'est tenu que pour choisir les destinataires ; les envois se font hors verrou.
- **Diffusion** : chaque message est encodé une seule fois, puis placé dans la file bornée de
  chaque session (512 messages). Un client qui ne lit plus est déconnecté, pour que la mémoire du
  serveur ne grossisse pas.
- **SQLite** (mode WAL) conserve les comptes, les salons et les empreintes des jetons. L'état
  temps réel (qui est connecté, où) reste en mémoire.
- **Fichier d'état** `data/run/status.json` réécrit toutes les 5 s, et **verrou d'instance**
  `data/run/server.lock` libéré par le système même après un arrêt brutal.

## Messagerie et images

- Les messages passent par le flux de contrôle (`send_message`, `fetch_messages`,
  `delete_message`) et sont stockés dans SQLite. Ils sont diffusés aux seules personnes autorisées
  à lire le salon.
- Les images empruntent des **flux QUIC dédiés**, pour ne pas retarder le contrôle ni la voix.
  Elles sont d'abord téléversées, et seul leur identifiant est joint au message. Le serveur vérifie
  le format d'après le contenu et stocke le fichier sous un nom aléatoire.
- Le client garde un cache de messages par salon, chargés à la demande par pages de 50, et un
  cache d'images en URL `blob:`. Les deux sont vidés à chaque nouvelle session.

## Client desktop

- `App` (Rust) détient les réglages, le moteur audio, la session et un numéro de *génération*
  qui invalide les tâches obsolètes après une déconnexion ou une reconnexion.
- Les événements envoyés à l'interface : `state` (instantané complet à chaque changement),
  `activity` (personnes qui parlent, niveau du micro, RTT, environ 12 fois par seconde, seulement
  quand la valeur change) et `notice` (messages éphémères).
- La reconnexion automatique attend 1, 2, 4, 8, 15 puis 30 s entre deux essais. Elle n'a lieu
  qu'après une perte réseau ou un arrêt du serveur, jamais après une expulsion ou une connexion
  ouverte ailleurs.
- Le push-to-talk lit l'état du clavier et de la souris toutes les 10 ms (`GetAsyncKeyState`
  sous Windows, X11 sous Linux, CoreGraphics sous macOS), sans intercepter la touche.
