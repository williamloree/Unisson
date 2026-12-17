# Protocole Unisson — version 1

## Transport

- **QUIC** (RFC 9000) sur un seul port UDP, `9987` par défaut, avec l'ALPN `unisson/1`.
- **TLS 1.3** uniquement, sans 0-RTT. Le client vérifie la signature de la poignée de main et
  épingle l'empreinte SHA-256 du certificat feuille (voir [ADR 0002](../decisions/0002-epinglage-certificat.md)).
- Le client ouvre d'abord **un flux bidirectionnel de contrôle**. Après l'authentification, il
  peut ouvrir d'autres flux bidirectionnels pour transférer des images, au plus 3 à la fois
  (voir *Images* plus bas).
- La voix circule en **datagrammes QUIC** (RFC 9221) : non fiables, mais chiffrés et soumis au
  contrôle de congestion.
- Le client envoie un *keep-alive* toutes les 4 s. Le délai d'inactivité est de 15 s côté client
  et de 20 s côté serveur.

## Contrôle

Chaque trame est une longueur (`u32` big-endian) suivie d'un JSON UTF-8, de 64 Kio au plus.
Le type est donné par le champ `type`.

### Ouverture

```json
→ {"type":"hello","protocol":1,"client":"unisson-desktop/0.1.0","username":"alice",
   "credentials":{"kind":"password","password":"…"},"server_password":"…","remember":true}
← {"type":"welcome","session":7,"server_name":"…","motd":"…","role":"member",
   "token":"…","max_bitrate":64000,"channels":[…],"users":[…]}
← {"type":"rejected","reason":"invalid_credentials","message":"…"}   (puis fermeture)
```

- `credentials.kind` vaut `password` ou `token`. Un jeton délivré par `welcome.token` permet de
  se reconnecter sans mot de passe pendant `auth.token_lifetime_days`. Le serveur n'en stocke
  que l'empreinte SHA-256.
- Si le nom est inconnu et que l'inscription est ouverte, le compte est créé. Le mot de passe
  doit alors comporter au moins 8 caractères, et `server_password` doit correspondre à
  `auth.registration_password` si celui-ci est défini.
- Valeurs possibles de `reason` : `protocol_mismatch`, `invalid_credentials`,
  `registration_closed`, `invalid_username`, `server_full`, `too_many_attempts`, `malformed`.
- Une nouvelle connexion du même compte ferme la précédente (code `5`, `replaced`).

### Messages du client

| `type` | Champs | Effet |
|---|---|---|
| `join_channel` | `channel` | Rejoint un salon vocal (rôle ≥ `join_role`) |
| `leave_channel` | — | Retourne dans le hall (aucun salon vocal) |
| `set_self_state` | `muted`, `deafened` | Coupe le micro ou le casque (`deafened` implique `muted`) |
| `create_channel` | `name`, `kind` (`voice` ou `text`) | Admin : crée un salon |
| `delete_channel` | `channel` | Admin : supprime un salon, avec ses messages et ses images |
| `kick` | `session`, `reason?` | Admin : expulse une personne qui n'est pas admin |
| `ping` | `nonce` | Le serveur répond `pong` |
| `send_message` | `channel`, `text`, `attachments?` | Publie dans un salon textuel (rôle ≥ `speak_role`) ; 4 000 caractères et 6 images au plus |
| `fetch_messages` | `channel`, `before?`, `limit` | Demande une page d'historique (100 messages au plus) |
| `delete_message` | `id` | Supprime un message (son auteur ou un admin) |

Dans un salon textuel, `join_role` règle la **lecture** et `speak_role` l'**écriture**.

### Messages du serveur

`channel_created`, `channel_deleted`, `user_connected`, `user_disconnected`, `user_moved`,
`user_state`, `error {code, message}`, `kicked {reason?}`, `pong`, `message_created {message}`,
`message_deleted {channel, id}` et `message_history {channel, messages, has_more}`.

`message_created` et `message_deleted` ne sont envoyés qu'aux personnes autorisées à lire le
salon. Un message a la forme
`{id, channel, author, text, attachments: [{id, filename, mime, size}], created_at}`.

## Images

Chaque transfert passe par son propre flux bidirectionnel QUIC : une trame JSON de requête, les
octets éventuels, puis une trame de réponse.

```text
téléversement   → {"type":"upload","filename":"x.png","mime":"image/png","size":N} + N octets
                ← {"type":"uploaded","attachment":{…}}   ou   {"type":"error","code":…,"message":…}
téléchargement  → {"type":"download","id":"…"}
                ← {"type":"media","mime":"image/png","size":N} + N octets   ou   {"type":"error",…}
```

- Le format est déterminé à partir du contenu, pas du type déclaré : seuls PNG, JPEG, GIF et WebP
  sont acceptés. La taille maximale est `media.max_upload_mb` (8 Mio par défaut), et le nombre de
  téléversements est limité par `media.uploads_per_minute`.
- Une image téléversée n'est visible que de son auteur tant qu'elle n'est pas jointe à un
  message, puis de tous ceux qui peuvent lire le salon. Une image jamais envoyée est supprimée
  après 24 h.
- Les fichiers sont stockés dans `data/media/<id>`, où `id` est une valeur aléatoire de 128 bits
  écrite en hexadécimal. Le nom de fichier d'origine sert uniquement à l'affichage.

Les codes d'erreur sont `permission_denied`, `not_found`, `invalid_request`, `rate_limited` et
`limit_reached`.

## Voix

```text
client → serveur   [1][seq u16][flags u8][opus …]
serveur → client   [1][sender u32][seq u16][flags u8][opus …]
```

- Le premier octet vaut `1` (voix). Les autres valeurs sont réservées.
- `seq` s'incrémente à chaque trame de 20 ms émise et repasse à 0 après 65535.
- Le bit 0 de `flags` signale la dernière trame d'une prise de parole.
- La charge Opus fait au plus 1 275 octets : 48 kHz, mono, trames de 20 ms, FEC intégrée.
- Le serveur ajoute l'identifiant de session de l'émetteur puis relaie le paquet tel quel aux
  autres membres du salon qui n'ont pas coupé leur casque. Il ignore la voix d'une session sans
  salon, dont le micro est coupé ou qui n'a pas le droit de parler. Il applique aussi une limite
  de débit (`limits.voice_packets_per_second`, 120 par défaut).

## Codes de fermeture QUIC

| Code | Sens |
|---|---|
| 0 | Fermeture normale |
| 1 | Arrêt du serveur (le client peut se reconnecter) |
| 2 | Expulsion |
| 3 | Connexion refusée (voir le message `rejected`) |
| 4 | Erreur de protocole |
| 5 | Session remplacée par une autre connexion du même compte |
| 6 | Client trop lent (file d'envoi pleine) |

## Évolution

Tout changement incompatible incrémente `PROTOCOL_VERSION` et l'ALPN. Un champ facultatif peut
être ajouté sans changer de version : les champs inconnus sont ignorés par `serde`, sauf dans la
configuration du serveur, qui les refuse.
