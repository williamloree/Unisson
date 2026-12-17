# Politique de sécurité

## Signaler une vulnérabilité

**Ne publiez pas de ticket public.** Écrivez aux mainteneurs avec la description, les étapes de
reproduction, l'impact et la version concernée. Une adresse dédiée et une clé PGP seront
publiées avant la première version publique.

Nous accusons réception sous 72 h, proposons un correctif ou une atténuation sous 30 jours pour
les failles graves, puis publions un avis en créditant la personne qui l'a signalée (si elle le
souhaite).

## Versions suivies

Seule la dernière version mineure reçoit des correctifs de sécurité tant que le projet est en 0.x.

## Modèle de sécurité (résumé)

| Élément | Mesure |
|---|---|
| Transport | QUIC + TLS 1.3 uniquement, sans 0-RTT ; voix et contrôle chiffrés |
| Identité du serveur | Empreinte du certificat épinglée à la première connexion ([ADR 0002](docs/decisions/0002-epinglage-certificat.md)) |
| Mots de passe | Argon2id (salage aléatoire), 8 caractères minimum |
| Jetons « rester connecté » | 256 bits aléatoires, seule l'empreinte SHA-256 est stockée ; durée limitée ; révoqués au changement de mot de passe |
| Autorisations | Toujours vérifiées côté serveur (rôle et droits du salon) |
| Abus | Connexions par IP, blocage après échecs d'authentification, limites de débit (contrôle, voix, téléversements), taille des messages bornée, déconnexion des clients trop lents |
| Images | Format vérifié d'après le contenu (PNG, JPEG, GIF, WebP), taille bornée, nom aléatoire sur disque, accès réservé aux lecteurs du salon |
| Journaux | Ni mot de passe, ni jeton, ni contenu des messages |
| Client | CSP stricte dans la WebView ; le jeton est stocké en clair dans le dossier de configuration de l'utilisateur (comme la plupart des clients de messagerie) |

### Limites connues

- Les messages et la voix sont chiffrés entre client et serveur, **pas de bout en bout** :
  l'administrateur du serveur peut lire les messages stockés.
- Le premier contact avec un serveur repose sur la vérification de l'empreinte par
  l'utilisateur.
- Aucun audit externe n'a encore été réalisé.
- Le fournisseur cryptographique `ring` n'offre pas encore d'échange de clés post-quantique
  ([ADR 0001](docs/decisions/0001-transport-quic.md)).
