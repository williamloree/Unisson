# Publier une version

## En résumé

```powershell
# 1. Décrire les changements sous « ## [Non publié] » dans CHANGELOG.md, puis committer.
# 2. Lancer la release :
./scripts/release.ps1 0.2.0
# 3. Attendre le workflow « Release » (≈ 20 min), relire le brouillon sur GitHub, cliquer « Publish ».
```

Dès la publication, les clients installés affichent « Unisson 0.2.0 est disponible » (au lancement,
ou au plus tard 6 heures après) et se mettent à jour en un clic.

## Ce que fait `scripts/release.ps1`

1. Vérifie : branche `main`, aucune modification en cours, à jour avec `origin/main`, tag libre,
   section « Non publié » du CHANGELOG non vide.
2. Lance `cargo test --workspace` et `npm run check` (`-SkipTests` pour passer).
3. Écrit la version dans `Cargo.toml`, `tauri.conf.json`, `package.json` (et les fichiers de verrou).
4. Transforme « Non publié » en `## [X.Y.Z] — date` et met à jour les liens de comparaison.
5. Commit « Version X.Y.Z », tag annoté `vX.Y.Z` (avec les notes), push de `main` et du tag
   (`-NoPush` pour pousser soi-même plus tard).

## Ce que fait le workflow « Release »

Déclenché par le tag (ou à la main depuis l'onglet *Actions* avec un tag existant) :

| Job | Produit |
|---|---|
| Brouillon de release | Release en brouillon, notes extraites du CHANGELOG |
| Client × 3 OS | Installeurs signés pour la mise à jour, `latest.json` pour les clients installés |
| Serveur × 3 OS | `unisson-server-vX.Y.Z-<os>.zip/.tar.gz` (serveur, sonde, docs, unité systemd) |

Tant que le brouillon n'est pas publié, rien n'est visible des utilisateurs : c'est le moment de
vérifier les fichiers et de tester un installeur.

## Mises à jour automatiques

- Le client interroge `https://github.com/williamloree/Unisson/releases/latest/download/latest.json`
  au lancement puis toutes les 6 heures. `latest` désigne la dernière release **publiée et non
  marquée « pré-version »**.
- Chaque paquet est signé avec une clé privée ; le client vérifie la signature avec la clé publique
  inscrite dans `apps/desktop/src-tauri/tauri.conf.json` (`plugins.updater.pubkey`). Une mise à jour
  dont la signature ne correspond pas est refusée.
- Sous Windows, l'installation se fait en mode « passif » (barre de progression, sans questions).

### Clé de signature (une seule fois)

La paire de clés a été générée dans `~/.tauri/unisson.key` (privée) et `~/.tauri/unisson.key.pub`
(publique). **La clé privée ne doit jamais être commitée ni partagée.** Pour que la CI puisse signer :

1. Copier la clé privée dans le presse-papiers :
   `Get-Content $env:USERPROFILE\.tauri\unisson.key -Raw | Set-Clipboard`
2. GitHub → dépôt → *Settings* → *Secrets and variables* → *Actions* → *New repository secret* :
   nom `TAURI_SIGNING_PRIVATE_KEY`, valeur : coller.
3. La clé a été générée sans mot de passe : le secret `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` est
   facultatif (laissez-le absent).

**Sauvegardez la clé privée** (gestionnaire de mots de passe) : si elle est perdue, les clients
installés ne pourront plus accepter de mise à jour et devront réinstaller manuellement une version
contenant une nouvelle clé publique.

## Serveur

Le serveur ne se met pas à jour seul : un administrateur choisit quand redémarrer son instance.
Procédure : [guide d'installation](installation/server.md#mise-à-jour-et-retour-arrière).
