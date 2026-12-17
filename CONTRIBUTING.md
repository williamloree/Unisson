# Contribuer à Unisson

Merci de votre intérêt ! Les retours d'usage (qualité de la voix, installation) sont aussi
précieux que le code.

## Signaler un bug

Ouvrez un ticket en indiquant :
- votre système d'exploitation et la version de Unisson (client et serveur) ;
- les étapes pour reproduire le problème, et ce que vous attendiez ;
- les journaux : `unisson-server logs -n 200` côté serveur, et la console du client lancé depuis
  un terminal (`RUST_LOG=debug`).

**Pas de mot de passe, de jeton ni de clé dans un ticket.** Pour une faille, voir
[SECURITY.md](SECURITY.md).

## Proposer une modification

1. Discutez d'abord des changements importants dans un ticket. Le périmètre est volontairement
   limité (voir [ROADMAP.md](ROADMAP.md)).
2. Une branche par sujet, des commits lisibles, en français ou en anglais.
3. Avant d'ouvrir la PR :
   ```bash
   cargo fmt --all
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   cd apps/desktop && npm run check && npm run build
   ```
4. Ajoutez des tests : unitaires pour la logique, de bout en bout (`crates/server/tests`) pour le
   protocole.
5. Documentez les décisions structurantes dans `docs/decisions/` (ADR).

Chaque PR est relue par au moins un mainteneur. En contribuant, vous acceptez que votre
contribution soit publiée sous licence Apache 2.0 et vous certifiez en avoir le droit
([Developer Certificate of Origin](https://developercertificate.org/), ligne `Signed-off-by`).

## Conventions

- Rust stable (1.89 ou plus), édition 2021. Pas d'`unsafe` sans justification écrite.
- Messages destinés aux utilisateurs en français. Commentaires : ils expliquent le pourquoi.
- Pas de nouvelle dépendance lourde sans discussion ; elle doit être sous licence compatible
  avec Apache 2.0.
- Interface : accessible au clavier, contrastes suffisants, sans animation gênante pendant le jeu.
