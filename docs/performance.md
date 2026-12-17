# Mesures de performance

Ces premières mesures servent de **référence** : elles ne sont pas des objectifs. Conformément au
cahier des charges, les objectifs chiffrés seront fixés à partir de mesures répétées sur du
matériel et des réseaux représentatifs (phase 3).

## Environnement de la mesure du 17 décembre 2026

| Élément | Valeur |
|---|---|
| Machine | Portable, Intel Core i5-1335U (10 cœurs / 12 threads), 16 Go de RAM |
| Système | Windows 11 Business |
| Compilation | `--release` (LTO, `codegen-units = 1`), rustc 1.99.1 |
| Réseau | Boucle locale (`127.0.0.1`) : **aucune** perte ni gigue réseau simulée |
| Charge | Clients synthétiques `unisson-probe bench` **sur la même machine** que le serveur |
| Flux | 50 paquets/s par orateur, charge utile de 100 octets (≈ Opus 40 kbit/s), trames de 20 ms |
| Durée | 20 s par scénario, après connexion de tous les clients |

Les clients synthétiques partagent le processeur avec le serveur : le CPU mesuré est celui du
seul processus serveur, mais la latence inclut la contention de la machine.

## Serveur

| Scénario | Paquets relayés | Perte | Latence p50 / p95 / p99 / max | CPU serveur (moyen / max, % d'un cœur) | RAM max |
|---|---|---|---|---|---|
| Au repos, 0 client | — | — | — | ≈ 0 | **12,5 Mo** |
| 20 clients, 2 salons, 1 orateur/salon | 18 018 | 0,00 % | 1,1 / 2,5 / 3,8 / 48,7 ms | 7,7 / 18,6 | 20,9 Mo |
| 100 clients, 10 salons, 2 orateurs/salon | 180 171 | 0,00 % | 2,9 / 5,5 / 7,4 / 23,6 ms | 75,3 / 101,2 | 23,7 Mo |
| 200 clients, 4 salons (50/salon), 1 orateur/salon | 196 196 | 0,00 % | 4,1 / 7,9 / 9,9 / 27,6 ms | 74,9 / 139,3 | 30,5 Mo |

La « latence » mesure le trajet client → serveur → client, de l'envoi du datagramme à sa
réception. Elle ne compte ni l'encodage, ni le tampon de gigue, ni la carte son.

**Lecture :** la mémoire reste très faible et stable, et rien n'est perdu jusqu'à environ
10 000 datagrammes relayés par seconde. Le coût CPU par datagramme relayé (environ 75 µs sous
Windows, chiffrement QUIC et un appel système par destinataire) est le premier axe
d'optimisation : envois groupés, GSO sous Linux, profilage.

## Client desktop

Mesures en release (`tauri build`), dans un salon vocal où une personne parle, avec le vrai
micro et la vraie sortie audio, en activation vocale. Chaque mesure dure de 15 à 20 s.

| Mesure | Valeur |
|---|---|
| CPU du cœur Rust, débruitage activé | 7,8 % d'un cœur |
| CPU total avec les processus WebView2 | 10,4 % d'un cœur |
| CPU du cœur Rust, débruitage désactivé | 14 à 16 % d'un cœur (voir ci-dessous) |
| Mémoire du cœur Rust (working set) | 41 Mo |
| Mémoire privée totale (cœur + 6 processus WebView2) | 167 Mo |

**À analyser :** le cas sans débruitage consomme davantage. L'hypothèse la plus probable : le
bruit ambiant franchit alors le seuil d'activation, et le client encode et émet en continu. La
fréquence variable d'un processeur de portable rend aussi ces mesures courtes bruitées. Il faudra
profiler la capture, l'encodage et le mixage, et comparer avec Mumble et Discord sur la même
machine, avant de fixer un objectif. La WebView représente l'essentiel de la mémoire ; le cœur
natif reste sobre.

## Latence de bout en bout (estimation)

| Étape | Durée |
|---|---|
| Trame de capture | 20 ms |
| File de capture et encodage | 0 à 10 ms |
| Réseau | RTT/2 |
| Tampon de gigue (adaptatif) | 40 à 60 ms (2 à 3 trames), jusqu'à 240 ms en réseau dégradé |
| Mixage et tampons de sortie | 10 à 20 ms |
| **Total hors réseau** | **≈ 70 à 110 ms** |

À mesurer en phase 3 avec un bouclage acoustique ou électrique (impulsion enregistrée de part
et d'autre).

## Reproduire

```bash
cargo build --release -p unisson-server -p unisson-probe
unisson-server init --bind 127.0.0.1:29987
# Dans config.toml : limits.max_clients_per_ip et server.max_clients ≥ nombre de clients,
# et assez de salons (unisson-server channel create …)
unisson-server start &
unisson-probe bench -s 127.0.0.1:29987 --insecure \
  --clients 100 --channels 10 --speakers 2 --seconds 20 --server-pid <PID>
```

Le banc affiche un tableau Markdown directement réutilisable ici. Les clients `bench-N` sont créés
par inscription : celle-ci doit être ouverte.
