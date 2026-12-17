# Feuille de route

L'ordre suit le cahier des charges : on n'ajoute une fonctionnalité que lorsque la voix,
l'installation, la sécurité et la stabilité sont suffisamment solides.

## ✅ 0.1 — MVP (fait)

- Voix Opus (FEC, PLC, gigue adaptative), RNNoise, activation vocale et push-to-talk global
- Serveur QUIC/TLS 1.3, salons, rôles, permissions, expulsion, limites anti-abus
- Salons textuels : historique, images, non-lus, suppression
- CLI : `init`, `start`, `status`, `logs`, `backup`, `restore`, `user`, `channel`, `fingerprint`
- Client desktop Tauri : thèmes, fenêtre réduite, reconnexion, volumes par personne
- Tests de bout en bout et banc de charge (`unisson-probe bench`)

## 0.2 — Stabilisation et bêta privée (phase 3)

- [ ] Mesure de la latence de bout en bout au casque, puis objectifs chiffrés publiés
- [ ] Optimisation du relais (envois groupés, GSO sous Linux) et profilage du client
- [ ] Tests multi-OS automatisés en CI, tests en réseau dégradé (pertes, gigue) avec `netem`
- [ ] Installeurs signés (Windows, macOS notarisé, AppImage/deb) et mise à jour automatique du client
- [ ] Service Windows natif (`unisson-server service install`)
- [ ] API d'administration locale (changements visibles sans redémarrage)
- [ ] Annulation d'écho (AEC) si elle est compatible avec la latence visée
- [ ] Audit de sécurité externe

## 0.3 — Publication open source (phase 4)

- [ ] Nom et marque définitifs, dépôt public, DCO
- [ ] Builds reproductibles, notices de licences générées automatiquement
- [ ] Documentation utilisateur illustrée

## 0.4 — Communauté enrichie (phase 5)

- [ ] Rôles personnalisés et permissions par salon depuis le client
- [ ] Invitations et liens d'accès ; bannissement et mise en sourdine par le serveur
- [ ] Réponses, mentions, réactions, modification de message, recherche
- [ ] Fichiers non image, aperçus de liens
- [ ] Notifications de bureau, présence enrichie, messages privés
- [ ] Outils de modération (signalements, journal d'audit)

## Plus tard

- Hébergement géré (voir [ADR 0004](docs/decisions/0004-communautes-et-modele-open-core.md))
- Partage d'écran et streaming, vidéo
- Applications mobiles
- API publique et bots, puis plugins
- Annuaire public optionnel des communautés, fédération
