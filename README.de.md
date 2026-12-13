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

[English](README.md) | [Français](README.fr.md) | [简体中文](README.zh.md) | [العربية](README.ar.md) | [Español](README.es.md) | [Italiano](README.it.md) | [日本語](README.ja.md) | **Deutsch** | [Русский](README.ru.md) | [हिन्दी](README.hi.md) | [Bahasa Indonesia](README.id.md) | [한국어](README.ko.md) | [Norsk](README.no.md) | [Svenska](README.sv.md) | [Suomi](README.fi.md) | [Dansk](README.da.md) | [Ελληνικά](README.el.md) | [Türkçe](README.tr.md) | [Polski](README.pl.md) | [Українська](README.uk.md) | [ไทย](README.th.md) | [Tiếng Việt](README.vi.md)

Ein in Rust geschriebener PHP-FPM-Pool-Monitor (ein Port von `fpm-monitor.c`) mit
einem interaktiven Terminal-Dashboard nach dem Vorbild von
[Ember](https://github.com/alexandre-daubois/ember). Er wird als einzelne,
abhängigkeitsfreie Binärdatei ausgeliefert und läuft unter **Linux, macOS und
Windows** auf **18 Zielarchitekturen**. Die Oberfläche ist über `--lang` in 22
Sprachen verfügbar (Standard: Englisch), und diese Dokumentation ist in 22
Sprachen übersetzt.

<p align="center">
  <img src="docs/screenshot.de.animated.svg" alt="fpm-monitor TUI — interaktives Dashboard (Deutsch)" width="700">
</p>

## Funktionen

- **CLI-Ausgabe**: Pool-Tabelle (pool, type, workers, running, idle, backlog,
  max_children, max_requests, Speicher) mit Details pro Worker (`-v`: PID, Status, RSS).
- **TUI-Dashboard** (`-t`): interaktive Oberfläche mit 4 Tabs.
  - **Überwachung**: Echtzeitstatus der Pools und ihrer Worker (Speicher pro Pool).
  - **Diagramme**: ein großes Diagramm pro Pool (Ember-Stil) mit `←`/`→`-Untertabs:
    `running`, `workers`, `idle`, `backlog` (immer sichtbar, auch wenn leer), dazu
    gestrichelte Schwellenwertlinien: `max_children` (grau), `max_requests` (rot),
    `min_spare` (rosa) und `max_spare` (violett) im `idle`-Panel.
  - **Protokolle**: pro Pool die neuesten Zeilen des PHP-Logs (`error_log`), der
    langsamen Abfragen (`slowlog`) und des **Access-Logs** (`access.log`, farbige
    HTTP-Codes), in Untertabs.
  - **Konfigurationen**: aus den Dateien gelesene Direktiven (`global` + Pools) in Untertabs.
- **Web-Dashboard** (`--watch`): dieselben vier Ansichten im Browser, unter
  `http://127.0.0.1:8471` von einem HTTP-Server ohne Abhängigkeiten bereitgestellt.
  Der Port wird mit `--port` gesetzt; die Daten werden im Hintergrund im
  `--interval`-Takt erfasst und die Seite behält 60 Verlaufspunkte für die Diagramme.
- Automatische Konfigurationserkennung (übliche Orte + `include`-Direktive).
- Keine Netzwerkaufrufe: alles wird direkt aus `/proc` gelesen (Prozesse, RSS,
  Status, Annahmewarteschlange der TCP-Sockets). Unter macOS und BSD werden dieselben
  Daten aus `ps` und `netstat` gelesen; eine FPM-Statuskonfiguration (`pm.status_path`)
  ist nicht erforderlich.
- **Portabel von Grund auf**: statische musl-Binärdateien für 10 Linux-Architekturen,
  glibc-Builds für die übrigen sowie macOS und Windows. Keine Laufzeitabhängigkeit,
  keine passende libc-Version nötig (außer den dokumentierten glibc-Builds).

## Screenshots

Web-Dashboard (`--watch`), aufgenommen mit den Demodaten: `fpm-monitor --watch --mock --control`.

**Überwachung** — Pools gruppiert unter dem Dienst, der sie ausführt (systemd-Unit, Befehl oder Container), Worker im Zustand D, Z oder T in Rot, mit der Zustandslegende.

<p align="center">
  <img src="docs/screenshots/web-monitoring.png" alt="fpm-monitor — Überwachung" width="800">
</p>

**Dienststeuerung** — Schaltflächen zum Starten, Stoppen, Neustarten und Neuladen je Dienst (`--control`); hier wurde die systemd-Unit gerade gestoppt.

<p align="center">
  <img src="docs/screenshots/web-services.png" alt="fpm-monitor — Dienststeuerung" width="800">
</p>

**Worker-Seite** — was ein Worker gerade tut: Zustand, Systemaufruf, die Datei oder der Socket, auf den er wartet, offene Dateien und sein letzter Slow-Log-Trace.

<p align="center">
  <img src="docs/screenshots/web-worker.png" alt="fpm-monitor — Worker-Seite" width="800">
</p>

**Logs** — Auswahl von Dienst, Pool und Logtyp, Suche in allen Logs und Filter nach HTTP-Status in den Zugriffslogs.

<p align="center">
  <img src="docs/screenshots/web-logs.png" alt="fpm-monitor — Logs" width="800">
</p>

**Diagramme** — Verlauf je Pool mit den Grenzlinien (max_children, Speicher).

<p align="center">
  <img src="docs/screenshots/web-graphs.png" alt="fpm-monitor — Diagramme" width="800">
</p>

**Konfigurationen** — Installationen je PHP-Version und die Direktiven jedes Pools, nach Dienst gruppiert.

<p align="center">
  <img src="docs/screenshots/web-configs.png" alt="fpm-monitor — Konfigurationen" width="800">
</p>

**PHP info** — das phpinfo() jedes Pools, ausgewählt aus einem nach Dienst gruppierten Menü.

<p align="center">
  <img src="docs/screenshots/web-phpinfo-menu.png" alt="fpm-monitor — PHP info" width="800">
</p>

**Dunkles Design** — folgt der Systemeinstellung und lässt sich in der Fußzeile umschalten.

<p align="center">
  <img src="docs/screenshots/web-dark.png" alt="fpm-monitor — Dunkles Design" width="800">
</p>

## Anforderungen

- **Rust 1.78+**, um aus dem Quellcode zu kompilieren (MSRV in der CI getestet).
- **Linux**: Für echte Daten wird `/proc` verwendet. Bei TCP-Sockets wird die
  Annahmewarteschlange aus `/proc/net/tcp` gelesen; bei Unix-Sockets wird nur
  `listen.backlog` als Maximum angezeigt.
- **macOS / FreeBSD / OpenBSD / NetBSD / DragonFly**: kein `/proc`; Prozesse und
  Sockets werden mit `ps` und `netstat` gelesen.
- **Windows**: Die CLI lässt sich bauen und ausführen (`--help`, `--mock`), aber
  PHP-FPM ist unter Windows nicht verfügbar, daher liefert die Live-Prozesserkennung
  einen ausdrücklichen Fehler.

## Installation

### Installationsskript (Linux und macOS)

Das Skript erkennt Betriebssystem und CPU-Architektur, lädt die passende Release-Binärdatei herunter und installiert `fpm-monitor` in einem Verzeichnis, das bereits im `PATH` liegt:

```sh
curl -fsSL https://raw.githubusercontent.com/filoucrackeur/fpm-monitor/main/install.sh | sh
```

- **Linux**: `/usr/local/bin`
- **macOS**: das `bin`-Verzeichnis von Homebrew, wenn Homebrew installiert ist (sonst `/usr/local/bin`)

`sudo` wird nur verwendet, wenn das Zielverzeichnis nicht beschreibbar ist.

```sh
./install.sh --bin target/release/fpm-monitor
./install.sh --version 1.10.0 --dir "$HOME/.local/bin"
./install.sh --uninstall
```

Für einen lokalen Build installiert `sudo make install` nach `/usr/local/bin` (mit `PREFIX=/opt/homebrew` in das Homebrew-Präfix).

Windows (PowerShell):

```powershell
.\install.ps1
```

Es installiert nach `%LOCALAPPDATA%\Programs\fpm-monitor\bin` und fügt das Verzeichnis dem Benutzer-`PATH` hinzu. Mit `-InstallDir`, `-Bin` und `-Uninstall` lässt sich das Ziel ändern, eine lokale Build-Datei installieren oder die Installation entfernen.

### Vorgebaute Binärdateien

Jede [Release](https://github.com/filoucrackeur/fpm-monitor/releases) enthält rohe
Binärdateien für alle unterstützten Ziele, ein Archiv pro Ziel (`.tar.gz` unter Unix,
`.zip` unter Windows), `.deb`/`.rpm`-Pakete und eine Homebrew-Formel.

Die Archive sind eigenständig: Jedes enthält die ausführbare Datei `fpm-monitor`,
`LICENSE` und `README.md`:

```sh
tar -xzf fpm-monitor-<version>-x86_64-unknown-linux-musl.tar.gz
./fpm-monitor-<version>-x86_64-unknown-linux-musl/fpm-monitor --help
```

Oder verwenden Sie direkt die rohe Binärdatei:

```sh
chmod +x fpm-monitor-x86_64-unknown-linux-musl
./fpm-monitor-x86_64-unknown-linux-musl --help
```

### Unterstützte Plattformen und Architekturen

| Plattform | Architekturen | Rust-Ziele | Verteilung |
| --------- | ------------- | ---------- | ---------- |
| Linux (statisches musl) | amd64, arm64, armv7, armv6, armv5, 386, i586, riscv64, ppc64le, ppc64 | `x86_64-…-musl`, `aarch64-…-musl`, `armv7-…-musleabihf`, `arm-…-musleabihf`, `armv5te-…-musleabi`, `i686-…-musl`, `i586-…-musl`, `riscv64gc-…-musl`, `powerpc64le-…-musl`, `powerpc64-…-musl` | Binärdatei, deb/rpm |
| Linux (glibc ≥ 2.17) | s390x, loong64, sparc64 | `s390x-unknown-linux-gnu`, `loongarch64-unknown-linux-gnu`, `sparc64-unknown-linux-gnu` | Binärdatei, deb/rpm |
| macOS 11+ | Apple Silicon, Intel | `aarch64-apple-darwin`, `x86_64-apple-darwin` | Binärdatei, Homebrew |
| Windows 10+ | x86_64, x86, arm64 | `x86_64-pc-windows-msvc`, `i686-pc-windows-msvc`, `aarch64-pc-windows-msvc` | `.exe` |
| Docker | amd64, arm64, ppc64le, riscv64 | `ghcr.io/filoucrackeur/fpm-monitor` | OCI-Image |

### Aus dem Quellcode

```sh
cargo build --release
# die Binärdatei liegt unter target/release/fpm-monitor
```

### Cross-Kompilierung

Die CI verwendet [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild), um
alle Linux-Binärdateien von einem einzigen x86_64-Runner aus zu erzeugen:

```sh
cargo install cargo-zigbuild
rustup target add aarch64-unknown-linux-musl
cargo zigbuild --release --target aarch64-unknown-linux-musl
# die Binärdatei liegt unter target/aarch64-unknown-linux-musl/release/fpm-monitor
```

Ersetzen Sie das Ziel durch ein beliebiges Triple aus der obigen Tabelle. Für die
Bereitstellung in einem `php:*-fpm-alpine`-Container:

```sh
docker cp target/aarch64-unknown-linux-musl/release/fpm-monitor php-fpm:/usr/local/bin/fpm-monitor
```

### Linux-Pakete (Red Hat / Debian)

`.deb`- und `.rpm`-Pakete sind an jede Release für amd64, arm64, armhf, armel, i386,
riscv64, ppc64el, ppc64, s390x, loong64 und sparc64 angehängt. Die musl-Pakete haben
keine externen Abhängigkeiten und funktionieren auf jeder aktuellen Version von RHEL,
Fedora, CentOS, Debian oder Ubuntu.

- **Red Hat, Fedora, CentOS**:
  ```sh
  sudo dnf install fpm-monitor-<version>-1.x86_64.rpm
  ```
- **Debian, Ubuntu**:
  ```sh
  sudo apt install ./fpm-monitor_<version>_amd64.deb
  ```
- Ersetzen Sie auf anderen Architekturen `amd64`/`x86_64` durch den passenden
  Paketnamen (`arm64`, `armhf`, `armel`, `i386`, `riscv64`, `ppc64el`, `ppc64`,
  `s390x`, `loong64`, `sparc64`).

Um die Archive und Pakete lokal aus einem vorhandenen `target/`-Verzeichnis neu zu
erstellen:

```sh
mkdir -p dist/bin
for t in x86_64-unknown-linux-musl aarch64-unknown-linux-musl; do
  cp "target/$t/release/fpm-monitor" "dist/bin/fpm-monitor-$t"
done
scripts/release-artifacts.sh <version> dist/bin dist
scripts/build-packages.sh <version> dist/bin dist   # benötigt nfpm im PATH
```

### macOS (Homebrew)

```sh
brew tap filoucrackeur/fpm-monitor
brew install fpm-monitor
```

### Docker

Ein Multi-Arch-Image wird in der GitHub Container Registry für `linux/amd64`,
`linux/arm64`, `linux/ppc64le` und `linux/riscv64` veröffentlicht:

```sh
docker pull ghcr.io/filoucrackeur/fpm-monitor:latest
docker run --rm --pid=host -v /etc/php-fpm.d:/etc/php-fpm.d:ro \
  -it ghcr.io/filoucrackeur/fpm-monitor:latest -t
```

`--pid=host` ermöglicht es dem Monitor, die PHP-FPM-Prozesse aus dem `/proc` des Hosts
zu lesen; binden Sie Ihre FPM-Pool-Konfiguration mit `-v` ein, damit die Pools erkannt
werden (die üblichen `/etc`-Pfade werden ebenfalls durchsucht).

## Verwendung

```
fpm-monitor [OPTIONS]

Optionen:
  -c, --config <PATH>     Zu analysierende php-fpm.conf-Datei oder Pool-Verzeichnis
  -v, --verbose           Details zu jedem Worker anzeigen (PID, Status, RSS)
      --color             Farbe erzwingen
      --no-color          Farbe deaktivieren
  -t, --tui               Interaktives Dashboard (Tabs, `←`/`→`-Untertabs)
      --interval <SEC>    Aktualisierungsintervall des TUI (Standard: 1)
      --watch             Web-Dashboard statt der CLI-Ansicht
      --port <PORT>       Port des Web-Dashboards (Standard 8471)
      --lang <LANG>       Sprache der Oberfläche: en, fr, zh, ar, es, it, ja, de,
                          ru, hi, id, ko, no, sv, fi, da, el, tr, pl, uk, th, vi
                          (Standard: en)
      --mock              Demodaten (lokaler Test)
  -h, --help              Diese Hilfe anzeigen
```

### Sprache der Oberfläche

`--lang` akzeptiert `en` (US, Standard), `fr`, `zh`, `ar`, `es`, `it`, `ja`, `de`, `ru`, `hi`, `id`, `ko`, `no`, `sv`, `fi`, `da`, `el`, `tr`, `pl`, `uk`, `th`, `vi`
(die Form `--lang=fr` wird ebenfalls akzeptiert). Sie gilt sowohl für das
TUI-Dashboard als auch für die CLI-Ausgabe (Kopfzeilen, Zusammenfassung, Legende)
und für `--help`.

### TUI-Dashboard

Das TUI füllt das gesamte Terminal (dynamische Größenanpassung) und bleibt
reaktionsfähig: Die Daten werden im Hintergrund im konfigurierten Intervall
aktualisiert (`--interval`, standardmäßig 1 s); selbst wenn ein `/proc`-Lesezugriff
langsam ist, läuft die Darstellung weiter.

| Taste            | Aktion                                    |
| ---------------- | ----------------------------------------- |
| `1` – `4`, `Tab` | Tab wechseln                              |
| `←` / `→`        | Untertabs durchlaufen (Pools/Konfiguration) |
| `↑` / `↓`        | Ansicht „Überwachung“ scrollen            |
| `q`, `Ctrl-C`    | Beenden                                   |

### Web-Dashboard

`--watch` liefert dieselben Daten als einseitige Webanwendung, statt die
CLI-Tabelle auszugeben:

```sh
fpm-monitor --watch                 # http://127.0.0.1:8471
fpm-monitor --watch --port 9000     # eigener Port
fpm-monitor --watch --mock          # Demodaten ohne PHP-FPM
```

Der Server lauscht nur auf der lokalen Schnittstelle, ohne externe
Abhängigkeiten, und die Seite fragt `/api/state` nach Pools, Worker-Details,
Logs, Konfigurationsdirektiven und den letzten 60 Messpunkten. Die Daten werden
im Hintergrund im `--interval`-Takt (standardmäßig 1 s) erfasst, sodass ein
langsamer Scan nie eine Anfrage blockiert. Die vier Tabs sind **Überwachung**,
**Diagramme**, **Logs** und **Konfigurationen**; `1`–`4` und `←`/`→` wählen Tabs
und Untertabs.

`--port` akzeptiert `1`–`65535` (`--port=9000` funktioniert ebenfalls); jeder
andere Wert endet mit Code `2`. Der Server sendet nie eine ausgehende Anfrage.

## Projektstruktur

| Datei             | Rolle                                                |
| ----------------- | ---------------------------------------------------- |
| `src/main.rs`     | CLI, Optionen, Orchestrierung                        |
| `src/config.rs`   | Konfigurationserkennung und -analyse                 |
| `src/proc.rs`     | Lesen von `/proc` (Worker, RSS, Status, TCP-Backlog) |
| `src/data.rs`     | Zusammenführen der Daten zu Tabellenzeilen           |
| `src/logs.rs`     | Lesen des PHP-Logs und der langsamen Abfragen        |
| `src/render.rs`   | Textausgabe (CLI-Tabelle)                            |
| `src/tui.rs`      | Interaktives Dashboard (4 Tabs, Diagramme)           |
| `src/web.rs`       | Webserver, Hintergrundsammlung, JSON-Momentaufnahme  |
| `src/web/index.html` | Eingebettetes einseitiges Web-Dashboard            |
| `src/i18n.rs`     | Lokalisierung (22 Sprachen, `--lang`)                 |
| `src/term.rs`     | Farberkennung / Stile                                |
| `tests/cli.rs`    | End-to-End-CLI-Tests (`--help`, `--mock`, i18n)      |
| `.github/workflows` | CI (Tests, Coverage, 18 Builds, QEMU-Smoke-Tests)  |

## Entwicklung

```sh
cargo build          # Build (Debug)
cargo test           # Unit- + Integrationstests
cargo clippy --all-targets -- -D warnings
cargo fmt --check    # Formatierung
```

Die CI führt die Testsuite unter Linux, macOS und Windows auf der MSRV (Rust 1.78)
aus, veröffentlicht das Coverage-Badge, kompiliert die 18 Release-Ziele
cross-platform und führt die Binärdateien fremder Architekturen unter QEMU aus.

## Mitwirken

Beiträge sind willkommen! Lies [CONTRIBUTING.md](CONTRIBUTING.md), bevor du ein
Issue oder einen Pull Request öffnest, beachte unseren
[Verhaltenskodex](CODE_OF_CONDUCT.md) und lies bei Nutzungsfragen
[SUPPORT.md](SUPPORT.md). Sicherheitsprobleme meldest du bitte vertraulich, wie in
[SECURITY.md](SECURITY.md) beschrieben.

## Lizenz

[MIT](LICENSE)
