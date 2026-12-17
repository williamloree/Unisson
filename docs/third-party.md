# Composants tiers

Principales dépendances et leurs licences, toutes compatibles avec Apache 2.0. La liste exhaustive
(dépendances transitives incluses) sera générée automatiquement par `cargo about` et
`license-checker` en CI avant chaque version publique.

| Composant | Usage | Licence |
|---|---|---|
| [libopus](https://opus-codec.org/) (via `opus`, `audiopus_sys`) | Codec vocal | BSD-3-Clause |
| [nnnoiseless](https://github.com/jneem/nnnoiseless) (portage de RNNoise) | Réduction de bruit | BSD-3-Clause |
| [quinn](https://github.com/quinn-rs/quinn) | QUIC | MIT / Apache-2.0 |
| [rustls](https://github.com/rustls/rustls), [ring](https://github.com/briansmith/ring) | TLS 1.3, cryptographie | Apache-2.0 / ISC / MIT |
| [rcgen](https://github.com/rustls/rcgen) | Certificat auto-signé | MIT / Apache-2.0 |
| [tokio](https://tokio.rs/) | Exécution asynchrone | MIT |
| [SQLite](https://sqlite.org/) (via `rusqlite`) | Base de données | Domaine public / MIT |
| [argon2](https://github.com/RustCrypto/password-hashes) | Hachage des mots de passe | MIT / Apache-2.0 |
| [cpal](https://github.com/RustAudio/cpal) | Périphériques audio | Apache-2.0 |
| [device_query](https://github.com/ostrosco/device_query) | Push-to-talk global | MIT |
| [Tauri](https://tauri.app/) | Application desktop | MIT / Apache-2.0 |
| [Svelte](https://svelte.dev/), [Vite](https://vitejs.dev/) | Interface | MIT |
| [clap](https://github.com/clap-rs/clap), [tracing](https://github.com/tokio-rs/tracing), [serde](https://serde.rs/) | CLI, journaux, sérialisation | MIT / Apache-2.0 |

Opus est libre de redevances : ses brevets sont concédés gratuitement par leurs détenteurs
(voir [opus-codec.org/license](https://opus-codec.org/license/)).
