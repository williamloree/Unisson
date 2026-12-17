# Journal des versions

Format inspiré de [Keep a Changelog](https://keepachangelog.com/fr/1.1.0/) ; le projet suit le
[versionnage sémantique](https://semver.org/lang/fr/).

## [Non publié]

## [0.1.0] — 2026-12-17

Première version : le MVP décrit dans le cahier des charges, plus les salons textuels.

### Voix
- Opus mono 48 kHz (24 à 64 kbit/s), FEC intégrée, masquage des pertes, tampon de gigue adaptatif.
- Réduction de bruit RNNoise, gain du micro, limiteur.
- Activation vocale à seuil réglable avec vumètre ; push-to-talk global clavier ou souris.
- Volume et coupure par personne, test du micro (retour local).

### Texte et images
- Salons textuels avec historique persistant et chargement par pages.
- Images PNG, JPEG, GIF, WebP (bouton, coller, glisser-déposer), visionneuse.
- Suppression par l'auteur ou un administrateur, indicateur de non-lus, salons en lecture seule.

### Serveur
- Transport QUIC + TLS 1.3 sur un seul port UDP, certificat auto-signé épinglé par les clients.
- Comptes (Argon2id), jetons « rester connecté », rôles invité / membre / admin, droits par salon.
- Limites anti-abus : connexions par IP, échecs d'authentification, débit des messages, de la voix
  et des envois d'images.
- SQLite, verrou d'instance, fichier d'état, journaux avec rotation.
- CLI : `init`, `start`, `status`, `check-config`, `logs`, `backup`, `restore`, `fingerprint`,
  `admin`, `user`, `channel`.

### Client desktop
- Tauri 2 + Svelte 5 : thèmes sombre et clair, taille du texte, mode fenêtre réduite.
- Reconnexion automatique, retour au dernier salon, connexion automatique au lancement.
- Mises à jour automatiques : vérification au lancement puis toutes les 6 heures, bandeau
  « Mettre à jour », téléchargement signé et redémarrage.

### Outils
- `unisson-probe` : test de voix (tonalité ou micro), écoute, envoi de messages, banc de charge.
- `scripts/release.ps1` : publication d'une version en une commande.

[Non publié]: https://github.com/williamloree/Unisson/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/williamloree/Unisson/releases/tag/v0.1.0
