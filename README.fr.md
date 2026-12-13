<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-dark.png">
    <img src="docs/logo.png" alt="fpm-monitor" width="760">
  </picture>
</p>

# fpm-monitor

[![CI](https://github.com/filoucrackeur/fpm-monitor/actions/workflows/ci.yml/badge.svg)](https://github.com/filoucrackeur/fpm-monitor/actions/workflows/ci.yml) [![Version](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/filoucrackeur/fpm-monitor/badges/version.json)](https://github.com/filoucrackeur/fpm-monitor/releases)
[![Coverage](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/filoucrackeur/fpm-monitor/badges/coverage.json)](https://github.com/filoucrackeur/fpm-monitor/actions/workflows/ci.yml) [![License](https://img.shields.io/github/license/filoucrackeur/fpm-monitor)](LICENSE) [![MSRV](https://img.shields.io/badge/MSRV-1.78-blue)](Cargo.toml)
![Rust](https://img.shields.io/badge/rust-2021-orange?logo=rust) ![Platforms](https://img.shields.io/badge/platforms-Linux%20%7C%20macOS%20%7C%20Windows-blue) ![Architectures](https://img.shields.io/badge/architectures-18%20targets-blueviolet) ![Static musl](https://img.shields.io/badge/static-musl-blue)
[![Docker](https://img.shields.io/badge/docker-ghcr.io-2496ED?logo=docker&logoColor=white)](https://github.com/filoucrackeur/fpm-monitor/pkgs/container/fpm-monitor) [![Downloads](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/filoucrackeur/fpm-monitor/badges/downloads.json)](https://github.com/filoucrackeur/fpm-monitor/releases) [![Issues](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/filoucrackeur/fpm-monitor/badges/issues.json)](https://github.com/filoucrackeur/fpm-monitor/issues) [![PRs welcome](https://img.shields.io/badge/PRs-welcome-brightgreen)](https://github.com/filoucrackeur/fpm-monitor/pulls) [![Last commit](https://img.shields.io/endpoint?url=https://raw.githubusercontent.com/filoucrackeur/fpm-monitor/badges/last-commit.json)](https://github.com/filoucrackeur/fpm-monitor/commits/main)

[English](README.md) | **Français** | [简体中文](README.zh.md) | [العربية](README.ar.md) | [Español](README.es.md) | [Italiano](README.it.md) | [日本語](README.ja.md) | [Deutsch](README.de.md) | [Русский](README.ru.md) | [हिन्दी](README.hi.md) | [Bahasa Indonesia](README.id.md) | [한국어](README.ko.md) | [Norsk](README.no.md) | [Svenska](README.sv.md) | [Suomi](README.fi.md) | [Dansk](README.da.md) | [Ελληνικά](README.el.md) | [Türkçe](README.tr.md) | [Polski](README.pl.md) | [Українська](README.uk.md) | [ไทย](README.th.md) | [Tiếng Việt](README.vi.md)

Moniteur de pools PHP-FPM écrit en Rust (un port de `fpm-monitor.c`), avec un
tableau de bord interactif en terminal inspiré d'[Ember](https://github.com/alexandre-daubois/ember).
Il est distribué sous la forme d'un binaire unique et sans dépendance, et
fonctionne sous **Linux, macOS et Windows**, sur **18 architectures cibles**.
L'interface est disponible en 22 langues (par défaut : l'anglais) via `--lang`,
et cette documentation est traduite en 22 langues.

<p align="center">
  <img src="docs/screenshot.fr.animated.svg" alt="fpm-monitor TUI — tableau de bord interactif (français)" width="700">
</p>

## Fonctionnalités

- **Sortie CLI** : tableau des pools (pool, type, workers, running, idle, backlog,
  max_children, max_requests, mémoire) avec le détail par worker (`-v` : pid, état, RSS).
- **Tableau de bord TUI** (`-t`) : interface interactive avec 4 onglets.
  - **Surveillance** : état en temps réel des pools et de leurs workers (mémoire par pool).
  - **Graphiques** : un grand graphique par pool (style Ember) avec des sous-onglets
    `←`/`→` : `running`, `workers`, `idle`, `backlog` (toujours affichés, même vides),
    ainsi que des lignes de seuil en pointillés : `max_children` (gris), `max_requests`
    (rouge), `min_spare` (rose) et `max_spare` (violet) sur le panneau `idle`.
  - **Journaux** : par pool, les dernières lignes du journal PHP (`error_log`), des
    requêtes lentes (`slowlog`) et du **journal d'accès** (`access.log`, codes HTTP
    colorés), dans des sous-onglets.
  - **Configurations** : directives lues dans les fichiers (`global` + pools) dans des sous-onglets.
- **Versions multiples de PHP-FPM** : les configurations dans
  `/etc/php/<version>/fpm`, `/usr/local/etc/php/<version>` et les installations
  Homebrew sont détectées séparément. La version est déduite du chemin de
  configuration et du processus maître, affichée en pastille à côté de chaque
  pool, listée dans la page Configurations, et distinguée quand deux versions
  définissent le même pool (`www@8.2`, `www@8.3`).
- **Tableau de bord web** (`--watch`) : les mêmes quatre vues dans le navigateur,
  plus un menu **PHP info** listant chaque pool : la sélection affiche le
  `phpinfo()` généré par ce pool lui-même. Une flamme rouge unie apparaît juste à
  gauche de la valeur de la mémoire uniquement lorsque celle-ci est rouge, dans
  le tableau de surveillance et le graphique mémoire. La carte mémoire du haut
  affiche aussi une flamme dès que la somme des RSS atteint 80 % de la RAM
  disponible sur la machine ou du budget `memory_limit` PHP : la flamme passe de
  l’orange (80 %) au rouge (100 % et plus). Les lignes de limite rouges en
  pointillés et les zones rouges signalent toujours `max_children` et la mémoire
  dans les graphiques ; sans `memory_limit` configuré, le RSS maximal observé
  sert de référence. La légende de chaque graphique identifie la courbe mesurée
  (trait plein) et chaque limite (trait en pointillés).
  Servi sur `http://127.0.0.1:8471` par un serveur HTTP sans dépendance. Le port
  se règle avec `--port` ; les données sont échantillonnées en arrière-plan à
  `--interval` et la page conserve 60 points d'historique pour ses graphiques. Un
  menu de langue propose les 22 locales (par défaut : la langue du navigateur ou
  du système, avec l'anglais en repli), le choix est mémorisé localement, et un
  thème clair/sombre suit la préférence du système.
- Découverte automatique de la configuration (emplacements habituels + directive `include`).
- **Pools regroupés par service** : chaque pool est listé sous le service qui le
  fait tourner, dans le tableau CLI, le TUI et toutes les pages du tableau de bord
  web. Un service est soit une **unité systemd** (`php8.2-fpm.service`, déduite
  du cgroup du master), soit une simple **commande** (`php-fpm -F` comme processus
  principal d'une image Docker, un démon lancé par `tini`, `supervisord`, un
  script d'init…). Avec `--control`, le tableau de bord web ajoute quatre petits
  boutons par service : démarrer, arrêter, redémarrer et recharger. Voir
  [Contrôle des services](#contrôle-des-services).
- **États des workers** : les workers dans l'état `D` (attente non
  interruptible, en général des E/S disque ou NFS), `Z` (zombie) ou `T` (stoppé)
  sont affichés en rouge. Chaque worker mène à sa propre page (`#worker/<pid>`)
  qui montre ce qu'il fait : appel système en cours, socket ou fichier attendu,
  fichiers ouverts, CPU, mémoire et sa dernière trace du journal lent. Une
  légende explique les lettres d'état `R`, `S`, `D`, `Z`, `T`.
- **Isolation par pool** : lorsqu'il est lancé par un utilisateur non-root, seuls les
  pools dont les workers tournent sous ce compte sont affichés. Root voit
  tous les pools. Voir [SECURITY.md](SECURITY.md).
- Aucun appel réseau : tout est lu directement depuis `/proc` (processus, RSS, état,
  file d'attente d'acceptation des sockets TCP). Sous macOS et BSD, les mêmes données
  sont lues via `ps` et `netstat` ; aucune configuration de statut FPM (`pm.status_path`)
  n'est nécessaire.
- **Portable par conception** : binaires statiques musl pour 10 architectures Linux,
  des builds glibc pour les autres, ainsi que macOS et Windows. Aucune dépendance à
  l'exécution, aucune version de libc à respecter (hormis les builds glibc documentés).

## Captures d'écran

Tableau de bord web (`--watch`), avec les données de démonstration : `fpm-monitor --watch --mock --control`.

**Surveillance** — pools regroupés sous le service qui les fait tourner (unité systemd, commande ou conteneur), workers dans l'état D, Z ou T en rouge, avec la légende des états.

<p align="center">
  <img src="docs/screenshots/web-monitoring.png" alt="fpm-monitor — Surveillance" width="800">
</p>

**Contrôle des services** — boutons démarrer, arrêter, redémarrer et recharger pour chaque service (`--control`) ; ici, l'unité systemd vient d'être arrêtée.

<p align="center">
  <img src="docs/screenshots/web-services.png" alt="fpm-monitor — Contrôle des services" width="800">
</p>

**Page d'un worker** — ce que fait un worker : état, appel système, fichier ou socket attendu, fichiers ouverts et dernière trace du journal lent.

<p align="center">
  <img src="docs/screenshots/web-worker.png" alt="fpm-monitor — Page d'un worker" width="800">
</p>

**Journaux** — choix du service, du pool et du type de journal, recherche sur tous les journaux et filtre par code HTTP sur les journaux d'accès.

<p align="center">
  <img src="docs/screenshots/web-logs.png" alt="fpm-monitor — Journaux" width="800">
</p>

**Graphiques** — historique par pool avec les lignes de limite (max_children, mémoire).

<p align="center">
  <img src="docs/screenshots/web-graphs.png" alt="fpm-monitor — Graphiques" width="800">
</p>

**Configurations** — installations par version de PHP et directives de chaque pool, regroupées par service.

<p align="center">
  <img src="docs/screenshots/web-configs.png" alt="fpm-monitor — Configurations" width="800">
</p>

**PHP info** — le phpinfo() de chaque pool, choisi dans un menu regroupé par service.

<p align="center">
  <img src="docs/screenshots/web-phpinfo-menu.png" alt="fpm-monitor — PHP info" width="800">
</p>

**Thème sombre** — suit la préférence du système et se change depuis le pied de page.

<p align="center">
  <img src="docs/screenshots/web-dark.png" alt="fpm-monitor — Thème sombre" width="800">
</p>

## Prérequis

- **Rust 1.78+** pour compiler depuis les sources (MSRV testée en CI).
- **Linux** : `/proc` est utilisé pour les données réelles. Pour les sockets TCP, la
  file d'attente d'acceptation est lue dans `/proc/net/tcp` ; pour les sockets unix,
  seul `listen.backlog` est affiché comme maximum.
- **macOS / FreeBSD / OpenBSD / NetBSD / DragonFly** : pas de `/proc` ; les processus
  et les sockets sont lus avec `ps` et `netstat`.
- **Windows** : la CLI compile et fonctionne (`--help`, `--mock`), mais PHP-FPM
  n'existe pas sous Windows ; la découverte des processus en direct renvoie donc une
  erreur explicite.

## Compatibilité PHP-FPM

`fpm-monitor` ne lie pas de bibliothèque PHP et n'a pas besoin de `pm.status_path`.
Il lit la configuration des pools, les journaux locaux et la table des processus :
il prend donc en charge les branches PHP-FPM encore supportées en amont, soit
**8.2, 8.3, 8.4, 8.5 et 8.6** en 2026. Les branches plus anciennes et en fin de vie
peuvent fonctionner, mais ne sont pas couvertes.

Les valeurs de configuration utilisant `${NOM}` ou `${NOM:-valeur}` sont
développées avec l'environnement du processus `fpm-monitor`, comme le fait PHP-FPM
au démarrage. Si PHP-FPM a été lancé avec un autre environnement, transmettez les
mêmes variables au moniteur afin que `user`, les chemins de socket et les chemins
de journaux soient résolus à l'identique. Le menu **PHP info** liste chaque pool
détecté : la sélection d'un pool lui demande son `phpinfo()` via FastCGI (son
socket `listen`). Les réglages propres au pool (`php_admin_value` /
`php_value`) sont donc affichés. Le script PHP temporaire est créé dans `/tmp`
et doit être lisible par les workers du pool ; un pool sans directive `listen`
ne peut pas être interrogé.

## Installation

### Script d'installation (Linux et macOS)

Le script détecte le système et l'architecture du processeur, télécharge le
binaire de la release correspondante et installe `fpm-monitor` dans un répertoire
déjà présent dans le `PATH` :

```sh
curl -fsSL https://raw.githubusercontent.com/filoucrackeur/fpm-monitor/main/install.sh | sh
```

- **Linux** : `/usr/local/bin`
- **macOS** : le répertoire `bin` de Homebrew lorsque Homebrew est installé
  (`/usr/local/bin` sinon)

`sudo` n'est utilisé que si le répertoire de destination n'est pas accessible en
écriture. Options :

```sh
# installer un binaire compilé localement au lieu de le télécharger
./install.sh --bin target/release/fpm-monitor

# choisir la release et/ou la destination
./install.sh --version 1.10.0 --dir "$HOME/.local/bin"

# le désinstaller
./install.sh --uninstall
```

Windows (PowerShell) :

```powershell
.\install.ps1
```

Le script installe dans `%LOCALAPPDATA%\Programs\fpm-monitor\bin` et ajoute ce
répertoire au `PATH` de l'utilisateur. Utilisez `-InstallDir` pour le changer,
`-Bin` pour un binaire local et `-Uninstall` pour le supprimer.

### Binaires précompilés

Chaque [release](https://github.com/filoucrackeur/fpm-monitor/releases) contient les
binaires bruts pour toutes les cibles prises en charge, une archive par cible
(`.tar.gz` sous Unix, `.zip` sous Windows), des paquets `.deb`/`.rpm` et une formule
Homebrew.

Les archives sont autonomes : chacune contient l'exécutable `fpm-monitor`, `LICENSE`
et `README.md` :

```sh
tar -xzf fpm-monitor-<version>-x86_64-unknown-linux-musl.tar.gz
./fpm-monitor-<version>-x86_64-unknown-linux-musl/fpm-monitor --help
```

Ou utilisez directement le binaire brut :

```sh
chmod +x fpm-monitor-x86_64-unknown-linux-musl
./fpm-monitor-x86_64-unknown-linux-musl --help
```

### Plateformes et architectures prises en charge

| Plateforme | Architectures | Cibles Rust | Distribution |
| ---------- | ------------- | ----------- | ------------ |
| Linux (musl statique) | amd64, arm64, armv7, armv6, armv5, 386, i586, riscv64, ppc64le, ppc64 | `x86_64-…-musl`, `aarch64-…-musl`, `armv7-…-musleabihf`, `arm-…-musleabihf`, `armv5te-…-musleabi`, `i686-…-musl`, `i586-…-musl`, `riscv64gc-…-musl`, `powerpc64le-…-musl`, `powerpc64-…-musl` | binaire, deb/rpm |
| Linux (glibc ≥ 2.17) | s390x, loong64, sparc64 | `s390x-unknown-linux-gnu`, `loongarch64-unknown-linux-gnu`, `sparc64-unknown-linux-gnu` | binaire, deb/rpm |
| macOS 11+ | Apple Silicon, Intel | `aarch64-apple-darwin`, `x86_64-apple-darwin` | binaire, Homebrew |
| Windows 10+ | x86_64, x86, arm64 | `x86_64-pc-windows-msvc`, `i686-pc-windows-msvc`, `aarch64-pc-windows-msvc` | `.exe` |
| Docker | amd64, arm64, ppc64le, riscv64 | `ghcr.io/filoucrackeur/fpm-monitor` | image OCI |

### Depuis les sources

```sh
cargo build --release
# le binaire se trouve dans target/release/fpm-monitor
```

Pour l'installer à l'échelle du système (préfixe par défaut : `/usr/local`) :

```sh
sudo make install
# ou choisir un autre préfixe, par exemple Homebrew sous macOS
sudo make install PREFIX=/opt/homebrew
```

La commande Cargo équivalente est `cargo install --path . --root /usr/local`.

### Compilation croisée

La CI utilise [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild) pour
produire tous les binaires Linux depuis un seul runner x86_64 :

```sh
cargo install cargo-zigbuild
rustup target add aarch64-unknown-linux-musl
cargo zigbuild --release --target aarch64-unknown-linux-musl
# le binaire se trouve dans target/aarch64-unknown-linux-musl/release/fpm-monitor
```

Remplacez la cible par n'importe quel triple du tableau ci-dessus. Pour déployer dans
un conteneur `php:*-fpm-alpine` :

```sh
docker cp target/aarch64-unknown-linux-musl/release/fpm-monitor php-fpm:/usr/local/bin/fpm-monitor
```

### Paquets Linux (Red Hat / Debian)

Des paquets `.deb` et `.rpm` sont joints à chaque release pour amd64, arm64, armhf,
armel, i386, riscv64, ppc64el, ppc64, s390x, loong64 et sparc64. Les paquets musl
n'ont aucune dépendance externe et fonctionnent sur toute version récente de RHEL,
Fedora, CentOS, Debian ou Ubuntu.

- **Red Hat, Fedora, CentOS** :
  ```sh
  sudo dnf install fpm-monitor-<version>-1.x86_64.rpm
  ```
- **Debian, Ubuntu** :
  ```sh
  sudo apt install ./fpm-monitor_<version>_amd64.deb
  ```
- Sur les autres architectures, remplacez `amd64`/`x86_64` par le nom de paquet
  correspondant (`arm64`, `armhf`, `armel`, `i386`, `riscv64`, `ppc64el`, `ppc64`,
  `s390x`, `loong64`, `sparc64`).

Si `apt` affiche `N: Download is performed unsandboxed as root ... user '_apt'
... Permission denied`, il s'agit d'un simple avertissement de sandbox : le
`.deb` se trouve dans un répertoire que l'utilisateur `_apt` ne peut pas
parcourir. Copiez-le dans `/tmp` et installez-le depuis cet emplacement :

```sh
cp fpm-monitor_<version>_amd64.deb /tmp/
sudo apt install /tmp/fpm-monitor_<version>_amd64.deb
```

Le menu PHP info envoie une requête FastCGI au socket `listen` de chaque pool :
aucun binaire `php-cgi` n'est nécessaire, mais le pool doit être joignable et ses
workers doivent pouvoir lire le script temporaire dans `/tmp`.

Pour reconstruire localement les archives et les paquets à partir d'un répertoire
`target/` existant :

```sh
mkdir -p dist/bin
for t in x86_64-unknown-linux-musl aarch64-unknown-linux-musl; do
  cp "target/$t/release/fpm-monitor" "dist/bin/fpm-monitor-$t"
done
scripts/release-artifacts.sh <version> dist/bin dist
scripts/build-packages.sh <version> dist/bin dist   # nécessite nfpm dans le PATH
```

### macOS (Homebrew)

```sh
brew tap filoucrackeur/fpm-monitor
brew install fpm-monitor
```

### Docker

Une image multi-arch est publiée sur le GitHub Container Registry pour
`linux/amd64`, `linux/arm64`, `linux/ppc64le` et `linux/riscv64` :

```sh
docker pull ghcr.io/filoucrackeur/fpm-monitor:latest
docker run --rm --pid=host -v /etc/php-fpm.d:/etc/php-fpm.d:ro \
  -it ghcr.io/filoucrackeur/fpm-monitor:latest -t
```

`--pid=host` permet au moniteur de lire les processus PHP-FPM depuis le `/proc` de
l'hôte ; montez votre configuration de pools avec `-v` pour que les pools soient
découverts (les chemins `/etc` habituels sont également analysés).

## Utilisation

```
fpm-monitor [OPTIONS]

Options:
  -c, --config <PATH>     Fichier php-fpm.conf ou dossier de pools à analyser
  -v, --verbose           Affiche le détail de chaque worker (pid, état, RSS)
      --color             Force la couleur
      --no-color          Désactive la couleur
  -t, --tui               Tableau de bord interactif (onglets, sous-onglets `←`/`→`)
      --interval <SEC>    Intervalle de rafraîchissement du TUI (1 par défaut)
      --watch             Tableau de bord web au lieu de la vue CLI
      --port <PORT>       Port du tableau de bord web (8471 par défaut)
      --control           Autorise les actions sur les services (start, stop,
                          restart, reload) depuis le tableau de bord web
      --lang <LANG>       Langue de l'interface : en, fr, zh, ar, es, it, ja, de,
                          ru, hi, id, ko, no, sv, fi, da, el, tr, pl, uk, th, vi
                          (par défaut : en)
      --mock              Données de démonstration (test local)
  -h, --help              Affiche cette aide
```

### Langue de l'interface

`--lang` accepte `en` (US, par défaut), `fr`, `zh`, `ar`, `es`, `it`, `ja`, `de`, `ru`, `hi`, `id`, `ko`, `no`, `sv`, `fi`, `da`, `el`, `tr`, `pl`, `uk`, `th`, `vi`
(la forme `--lang=fr` est également acceptée). Elle s'applique au tableau de bord
TUI ainsi qu'à la sortie CLI (en-têtes, résumé, légende) et à `--help`.

### Tableau de bord TUI

Le TUI occupe tout le terminal (redimensionnement dynamique) et reste réactif : les
données sont rafraîchies en arrière-plan à l'intervalle configuré (`--interval`, 1 s
par défaut) ; même si une lecture de `/proc` est lente, le rendu continue.

| Touche           | Action                                     |
| ---------------- | ------------------------------------------ |
| `1` – `4`, `Tab` | Changer d'onglet                           |
| `←` / `→`        | Parcourir les sous-onglets (pools/config)  |
| `↑` / `↓`        | Faire défiler la vue Surveillance          |
| `q`, `Ctrl-C`    | Quitter                                    |

### Tableau de bord web

`--watch` sert les mêmes données sous forme d'application web d'une seule page
au lieu d'afficher le tableau CLI :

```sh
fpm-monitor --watch                 # http://127.0.0.1:8471
fpm-monitor --watch --port 9000     # port personnalisé
fpm-monitor --watch --mock          # données de démo, sans PHP-FPM
```

Le serveur n'écoute que sur la boucle locale, sans aucune dépendance externe, et
la page interroge `/api/state` pour les pools, le détail des workers, les
journaux, les directives de configuration et les 60 derniers échantillons. La
route `/api/i18n` fournit le catalogue de libellés des 22 locales. Les données
sont collectées en arrière-plan à `--interval` (1 s par défaut), donc un scan
lent ne bloque jamais une requête. Les quatre onglets sont **Surveillance**,
**Graphiques**, **Journaux** et **Configurations** ; `1`–`4` et `←`/`→`
sélectionnent les onglets et sous-onglets. Le menu de langue suit la préférence
du navigateur ou du système à la première visite (repli : anglais), mémorise le
choix dans `localStorage` et bascule le document en droite-à-gauche pour l'arabe.
Les polices Fira Sans et Fira Mono de php.net sont embarquées dans le binaire et
servies localement : la typographie est identique à celle de php.net, sans aucune
requête sortante.

`--port` accepte `1`–`65535` (`--port=9000` fonctionne aussi) ; toute autre
valeur quitte avec le code `2`. Le serveur n'émet jamais de requête sortante et
ne répond qu'aux requêtes adressées à `127.0.0.1`, `localhost` ou `[::1]` :
derrière un reverse proxy, transmettez l'un de ces noms dans l'en-tête `Host`.

### Contrôle des services

Le tableau de bord est en lecture seule par défaut : les boutons démarrer /
arrêter / redémarrer / recharger de chaque service sont affichés mais désactivés.
Lancez le moniteur avec `--control` pour les activer :

```sh
sudo fpm-monitor --watch --control
```

La manière d'exécuter une action dépend de ce qui fait tourner le master :

| Service | Démarrer | Arrêter | Redémarrer | Recharger |
| ------- | -------- | ------- | ---------- | --------- |
| unité systemd | `systemctl start` | `systemctl stop` | `systemctl restart` | `systemctl reload` |
| commande, même espace de PID | le binaire avec son `--fpm-config`, en démon | `SIGQUIT` (gracieux) | arrêt puis démarrage | `SIGUSR2` |
| commande, PID 1 d'un conteneur ou vue depuis l'hôte | — | — | — | `SIGUSR2` |

Un master qui est le processus principal d'un conteneur ne peut pas être arrêté
sans arrêter le conteneur, ni relancé de l'extérieur : seul le rechargement est
proposé, et le runtime de conteneurs (`docker restart`…) reste le moyen de le
redémarrer. Une unité n'est retenue que si systemd est le parent direct du
master, et son PID principal est revérifié avant chaque action.

Le moniteur agit avec ses propres privilèges : il doit avoir le droit de lancer
`systemctl` ou d'envoyer un signal au master (même utilisateur, ou root).
Sous Linux, seuls l'utilisateur qui exécute le moniteur (ou celui qui l'a lancé
avec `sudo`) et root peuvent déclencher une action ; sous macOS et BSD, tout
utilisateur local pouvant joindre le port le peut : lisez
[SECURITY.md](SECURITY.md) avant d'activer `--control` sur une machine partagée.

### États des workers

Chaque worker affiche la lettre d'état fournie par le noyau : `R` en cours
d'exécution, `S` en veille (inactif, ou en attente des E/S d'une requête), et en
rouge `D` (attente non interruptible, en général des E/S disque ou NFS), `Z`
(zombie : terminé mais pas encore récupéré par le master) et `T` (stoppé par un
signal ou un débogueur). La page du worker lit l'appel système, la pile noyau et
les fichiers ouverts dans `/proc` ; sans les privilèges root, ils sont souvent
illisibles et la page indique que la vue est limitée.

## Structure du projet

| Fichier            | Rôle                                                |
| ------------------ | --------------------------------------------------- |
| `src/main.rs`      | CLI, options, orchestration                         |
| `src/config.rs`    | Découverte et analyse de la configuration           |
| `src/proc.rs`      | Lecture de `/proc` (workers, RSS, état, backlog TCP) |
| `src/service.rs`   | Détection des services (systemd / commande) et actions |
| `src/worker.rs`    | États des workers et page de détail d'un worker      |
| `src/data.rs`      | Fusion des données en lignes, regroupées par service |
| `src/logs.rs`      | Lecture du journal PHP et des requêtes lentes       |
| `src/render.rs`    | Sortie texte (tableau CLI)                          |
| `src/tui.rs`       | Tableau de bord interactif (4 onglets, graphiques)  |
| `src/web.rs`       | Serveur web, échantillonnage, instantané JSON        |
| `src/web/index.html` | Tableau de bord web d'une seule page embarqué     |
| `src/i18n.rs`      | Localisation (22 langues, `--lang`)                  |
| `src/term.rs`      | Détection des couleurs / styles                     |
| `tests/cli.rs`     | Tests CLI de bout en bout (`--help`, `--mock`, i18n) |
| `.github/workflows` | CI (tests, couverture, 18 builds, tests de fumée QEMU) |

## Développement

```sh
cargo build          # compilation (debug)
cargo test           # tests unitaires + d'intégration
cargo clippy --all-targets -- -D warnings
cargo fmt --check    # formatage
```

La CI exécute la suite de tests sous Linux, macOS et Windows, sur la MSRV (Rust 1.78),
publie le badge de couverture, compile en croisé les 18 cibles de release et exécute
les binaires d'architectures étrangères sous QEMU.

## Contribuer

Les contributions sont les bienvenues ! Lisez [CONTRIBUTING.md](CONTRIBUTING.md)
avant d'ouvrir une issue ou une pull request, respectez notre
[Code de conduite](CODE_OF_CONDUCT.md), et consultez [SUPPORT.md](SUPPORT.md)
pour les questions d'utilisation. Signalez les problèmes de sécurité de manière
privée, comme décrit dans [SECURITY.md](SECURITY.md).

## Licence

[MIT](LICENSE)
