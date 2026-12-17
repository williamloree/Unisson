# ADR 0002 — Épinglage du certificat à la première connexion

- **Statut :** accepté (MVP)
- **Date :** 2026-12-17

## Contexte

Un serveur auto-hébergé n'a généralement ni nom de domaine ni certificat signé par une autorité.
Désactiver la vérification exposerait les utilisateurs à une interception ; exiger un certificat
public rendrait l'installation difficile.

## Décision

- `unisson-server init` génère un certificat auto-signé, conservé dans `data/tls`.
- À la première connexion, le client affiche l'**empreinte SHA-256** et demande confirmation,
  comme le fait SSH. Une fois acceptée, l'empreinte est mémorisée.
- À chaque connexion suivante, une empreinte différente bloque la connexion et affiche un
  avertissement explicite. Il faut une confirmation volontaire pour passer outre.
- La signature de la poignée de main TLS 1.3 reste vérifiée normalement.
- Un administrateur peut fournir son propre certificat (`tls.cert`, `tls.key`) ; l'épinglage
  s'applique de la même façon.

## Conséquences

- La sécurité dépend de la vérification de l'empreinte lors du premier contact.
  `unisson-server fingerprint` permet de la communiquer.
- Renouveler un certificat déclenche un avertissement chez tous les clients. Une piste pour plus
  tard : épingler la clé publique plutôt que le certificat, ou accepter une chaîne publique valide
  pour les serveurs hébergés.
