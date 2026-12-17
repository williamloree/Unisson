# ADR 0001 — Transport QUIC avec relais serveur

- **Statut :** accepté (MVP)
- **Date :** 2026-12-17

## Contexte

La voix doit être chiffrée et à faible latence, et elle doit tolérer les pertes : un paquet en
retard est inutile, il ne faut donc pas le retransmettre. Le contrôle (salons, droits) doit être
fiable et ordonné. Le serveur doit être simple à ouvrir derrière un pare-feu.

## Options étudiées

1. **TCP+TLS pour le contrôle, UDP chiffré « maison » pour la voix** (modèle Mumble) : éprouvé,
   mais il faut deux ports, une crypto applicative à maintenir et un échange de clés.
2. **WebRTC** : NAT, SRTP et contrôle de congestion intégrés, mais une pile lourde (ICE, DTLS,
   SDP) et complexe à embarquer côté serveur.
3. **QUIC** (`quinn`) : un seul port UDP, TLS 1.3 intégré, des flux fiables pour le contrôle et
   des datagrammes non fiables (RFC 9221) pour la voix, avec migration de connexion et
   *keep-alive*.

## Décision

Retenir **QUIC** : un flux bidirectionnel pour le contrôle, d'autres flux pour les transferts
d'images, des datagrammes pour la voix. Le serveur **relaie** l'Opus sans le décoder. Le **P2P**
est exclu du MVP : il compliquerait la traversée NAT, la modération et la confidentialité des
adresses IP.

Le fournisseur cryptographique est **ring** plutôt qu'aws-lc-rs, car il compile sans CMake ni
NASM. rustls le marque désormais comme déprécié, faute d'échange de clés post-quantique : il
faudra réévaluer ce choix (aws-lc-rs, ou ring s'il ajoute ML-KEM) avant la version 1.0.

## Conséquences

- Les mesures montrent environ 0,75 cœur pour 10 000 datagrammes relayés par seconde sous
  Windows : un chiffrement et un appel système par destinataire. Pistes : GSO/GRO sous Linux,
  regroupement des envois, profilage.
- La latence est dominée par le tampon de gigue et les tampons de la carte son, pas par le
  transport.
