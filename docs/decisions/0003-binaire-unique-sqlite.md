# ADR 0003 — Un binaire unique et SQLite

- **Statut :** accepté (MVP)
- **Date :** 2026-12-17

## Décision

- `unisson-server` réunit le serveur et la CLI d'administration : un seul fichier à déployer,
  une seule version, des commandes cohérentes (`init`, `start`, `status`, `backup`…).
- Les données persistantes sont dans **SQLite** en mode WAL : comptes, salons, messages, jetons
  hachés, métadonnées des images. Les images elles-mêmes sont des fichiers dans `data/media`.
- L'état temps réel (sessions, présence dans les salons) reste **en mémoire**.
- Un **verrou de fichier** (`data/run/server.lock`) empêche deux instances d'utiliser les mêmes
  données. Le système le libère même après un arrêt brutal.

## Conséquences

- Aucun service externe n'est nécessaire, et la sauvegarde se fait à chaud avec l'API de
  sauvegarde de SQLite.
- La CLI agit directement sur la base. Les changements de salons faits pendant que le serveur
  tourne ne sont visibles qu'après un redémarrage. Une API d'administration locale (socket Unix
  ou tube nommé) pourra lever cette limite.
- Une seule écriture SQLite à la fois suffit largement pour une communauté. Pour de très gros
  serveurs, une base PostgreSQL pourrait devenir optionnelle derrière une interface d'accès aux
  données.
