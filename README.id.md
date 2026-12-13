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

[English](README.md) | [Français](README.fr.md) | [简体中文](README.zh.md) | [العربية](README.ar.md) | [Español](README.es.md) | [Italiano](README.it.md) | [日本語](README.ja.md) | [Deutsch](README.de.md) | [Русский](README.ru.md) | [हिन्दी](README.hi.md) | **Bahasa Indonesia** | [한국어](README.ko.md) | [Norsk](README.no.md) | [Svenska](README.sv.md) | [Suomi](README.fi.md) | [Dansk](README.da.md) | [Ελληνικά](README.el.md) | [Türkçe](README.tr.md) | [Polski](README.pl.md) | [Українська](README.uk.md) | [ไทย](README.th.md) | [Tiếng Việt](README.vi.md)

Monitor pool PHP-FPM yang ditulis dalam Rust (port dari `fpm-monitor.c`), dengan
dasbor terminal interaktif yang terinspirasi oleh
[Ember](https://github.com/alexandre-daubois/ember). Dirilis sebagai satu biner
tanpa dependensi dan berjalan di **Linux, macOS, dan Windows**, pada **18
arsitektur target**. Antarmuka tersedia dalam 22 bahasa (default: Inggris)
melalui `--lang`, dan dokumentasi ini diterjemahkan ke dalam 22 bahasa.

<p align="center">
  <img src="docs/screenshot.en.animated.svg" alt="Dasbor interaktif fpm-monitor TUI (Inggris)" width="700">
</p>

## Fitur

- **Keluaran CLI**: tabel pool (pool, type, workers, running, idle, backlog,
  max_children, max_requests, memori) dengan detail per worker (`-v`: pid,
  status, RSS).
- **Dasbor TUI** (`-t`): antarmuka interaktif dengan 4 tab.
  - **Pemantauan**: status real-time pool dan worker-nya (memori per pool).
  - **Grafik**: satu grafik besar per pool (gaya Ember) dengan sub-tab `←`/`→`:
    `running`, `workers`, `idle`, `backlog` (selalu ditampilkan, bahkan saat
    kosong), plus garis ambang putus-putus: `max_children` (abu-abu),
    `max_requests` (merah), `min_spare` (merah muda) dan `max_spare` (ungu) pada
    panel `idle`.
  - **Log**: per pool, baris terbaru log PHP (`error_log`), kueri lambat
    (`slowlog`) dan **log akses** (`access.log`, kode HTTP berwarna), dalam
    sub-tab.
  - **Konfigurasi**: direktif yang dibaca dari berkas (`global` + pool) dalam
    sub-tab.
- **Dasbor web** (`--watch`): empat tampilan yang sama di browser, disajikan di
  `http://127.0.0.1:8471` oleh server HTTP tanpa dependensi. Port diatur dengan
  `--port`; data diambil di latar belakang pada `--interval` dan halaman menyimpan
  60 titik riwayat untuk grafiknya.
- Penemuan konfigurasi otomatis (lokasi umum + direktif `include`).
- Tanpa panggilan jaringan: semuanya dibaca langsung dari `/proc` (proses, RSS,
  status, antrean penerimaan soket TCP). Di macOS dan BSD, data yang sama dibaca
  dari `ps` dan `netstat`; tidak diperlukan konfigurasi status FPM
  (`pm.status_path`).
- **Portabel secara desain**: biner musl statis untuk 10 arsitektur Linux, build
  glibc untuk sisanya, plus macOS dan Windows. Tanpa dependensi runtime, tanpa
  versi libc yang harus dicocokkan (kecuali build glibc yang didokumentasikan).

## Tangkapan layar

Dasbor web (`--watch`), diambil dengan data demo: `fpm-monitor --watch --mock --control`.

**Pemantauan** — pool dikelompokkan di bawah layanan yang menjalankannya (unit systemd, perintah, atau kontainer), worker dalam status D, Z, atau T berwarna merah, dengan legenda status.

<p align="center">
  <img src="docs/screenshots/web-monitoring.png" alt="fpm-monitor — Pemantauan" width="800">
</p>

**Kontrol layanan** — tombol mulai, hentikan, mulai ulang, dan muat ulang untuk setiap layanan (`--control`); di sini unit systemd baru saja dihentikan.

<p align="center">
  <img src="docs/screenshots/web-services.png" alt="fpm-monitor — Kontrol layanan" width="800">
</p>

**Halaman worker** — apa yang sedang dilakukan worker: status, panggilan sistem, berkas atau soket yang ditunggu, berkas terbuka, dan jejak log lambat terakhirnya.

<p align="center">
  <img src="docs/screenshots/web-worker.png" alt="fpm-monitor — Halaman worker" width="800">
</p>

**Log** — pilihan layanan, pool, dan jenis log, pencarian di semua log, serta filter kode HTTP pada log akses.

<p align="center">
  <img src="docs/screenshots/web-logs.png" alt="fpm-monitor — Log" width="800">
</p>

**Grafik** — riwayat per pool dengan garis batas (max_children, memori).

<p align="center">
  <img src="docs/screenshots/web-graphs.png" alt="fpm-monitor — Grafik" width="800">
</p>

**Konfigurasi** — instalasi per versi PHP dan direktif setiap pool, dikelompokkan per layanan.

<p align="center">
  <img src="docs/screenshots/web-configs.png" alt="fpm-monitor — Konfigurasi" width="800">
</p>

**PHP info** — phpinfo() setiap pool, dipilih dari menu yang dikelompokkan per layanan.

<p align="center">
  <img src="docs/screenshots/web-phpinfo-menu.png" alt="fpm-monitor — PHP info" width="800">
</p>

**Tema gelap** — mengikuti preferensi sistem dan dapat diubah dari footer.

<p align="center">
  <img src="docs/screenshots/web-dark.png" alt="fpm-monitor — Tema gelap" width="800">
</p>

## Persyaratan

- **Rust 1.78+** untuk mengompilasi dari sumber (MSRV diuji di CI).
- **Linux**: `/proc` digunakan untuk data nyata. Untuk soket TCP, antrean
  penerimaan dibaca dari `/proc/net/tcp`; untuk soket unix hanya `listen.backlog`
  yang ditampilkan sebagai nilai maksimum.
- **macOS / FreeBSD / OpenBSD / NetBSD / DragonFly**: tanpa `/proc`; proses dan
  soket dibaca dengan `ps` dan `netstat`.
- **Windows**: CLI dapat dibangun dan dijalankan (`--help`, `--mock`), tetapi
  PHP-FPM tidak tersedia di Windows, sehingga penemuan proses langsung
  mengembalikan galat yang eksplisit.

## Instalasi

### Skrip pemasang (Linux dan macOS)

Skrip mendeteksi sistem operasi dan arsitektur CPU, mengunduh biner rilis yang sesuai, lalu memasang `fpm-monitor` ke direktori yang sudah ada di `PATH`:

```sh
curl -fsSL https://raw.githubusercontent.com/filoucrackeur/fpm-monitor/main/install.sh | sh
```

- **Linux**: `/usr/local/bin`
- **macOS**: direktori `bin` Homebrew jika Homebrew terpasang (`/usr/local/bin` jika tidak)

`sudo` hanya digunakan jika direktori tujuan tidak dapat ditulis.

```sh
./install.sh --bin target/release/fpm-monitor
./install.sh --version 1.10.0 --dir "$HOME/.local/bin"
./install.sh --uninstall
```

Untuk build lokal, `sudo make install` memasang ke `/usr/local/bin` (gunakan `PREFIX=/opt/homebrew` untuk awalan Homebrew).

Windows (PowerShell):

```powershell
.\install.ps1
```

Skrip memasang ke `%LOCALAPPDATA%\Programs\fpm-monitor\bin` dan menambahkan direktori tersebut ke `PATH` pengguna. Gunakan `-InstallDir`, `-Bin`, dan `-Uninstall` untuk mengubah tujuan, memasang build lokal, atau menghapusnya.

### Biner siap pakai

Setiap [release](https://github.com/filoucrackeur/fpm-monitor/releases) berisi
biner mentah untuk semua target yang didukung, satu arsip per target (`.tar.gz`
di Unix, `.zip` di Windows), paket `.deb`/`.rpm`, dan formula Homebrew.

Arsip bersifat mandiri: masing-masing berisi eksekutabel `fpm-monitor`,
`LICENSE`, dan `README.md`:

```sh
tar -xzf fpm-monitor-<version>-x86_64-unknown-linux-musl.tar.gz
./fpm-monitor-<version>-x86_64-unknown-linux-musl/fpm-monitor --help
```

Atau gunakan biner mentah secara langsung:

```sh
chmod +x fpm-monitor-x86_64-unknown-linux-musl
./fpm-monitor-x86_64-unknown-linux-musl --help
```

### Platform dan arsitektur yang didukung

| Platform | Arsitektur | Target Rust | Distribusi |
| -------- | ---------- | ----------- | ---------- |
| Linux (musl statis) | amd64, arm64, armv7, armv6, armv5, 386, i586, riscv64, ppc64le, ppc64 | `x86_64-…-musl`, `aarch64-…-musl`, `armv7-…-musleabihf`, `arm-…-musleabihf`, `armv5te-…-musleabi`, `i686-…-musl`, `i586-…-musl`, `riscv64gc-…-musl`, `powerpc64le-…-musl`, `powerpc64-…-musl` | biner, deb/rpm |
| Linux (glibc ≥ 2.17) | s390x, loong64, sparc64 | `s390x-unknown-linux-gnu`, `loongarch64-unknown-linux-gnu`, `sparc64-unknown-linux-gnu` | biner, deb/rpm |
| macOS 11+ | Apple Silicon, Intel | `aarch64-apple-darwin`, `x86_64-apple-darwin` | biner, Homebrew |
| Windows 10+ | x86_64, x86, arm64 | `x86_64-pc-windows-msvc`, `i686-pc-windows-msvc`, `aarch64-pc-windows-msvc` | `.exe` |
| Docker | amd64, arm64, ppc64le, riscv64 | `ghcr.io/filoucrackeur/fpm-monitor` | image OCI |

### Dari sumber

```sh
cargo build --release
# biner berada di target/release/fpm-monitor
```

### Kompilasi silang

[cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild) digunakan oleh CI
untuk menghasilkan semua biner Linux dari satu runner x86_64:

```sh
cargo install cargo-zigbuild
rustup target add aarch64-unknown-linux-musl
cargo zigbuild --release --target aarch64-unknown-linux-musl
# biner berada di target/aarch64-unknown-linux-musl/release/fpm-monitor
```

Ganti target dengan triple mana pun dari tabel di atas. Untuk men-deploy di dalam
kontainer `php:*-fpm-alpine`:

```sh
docker cp target/aarch64-unknown-linux-musl/release/fpm-monitor php-fpm:/usr/local/bin/fpm-monitor
```

### Paket Linux (Red Hat / Debian)

Paket `.deb` dan `.rpm` dilampirkan pada setiap rilis untuk amd64, arm64, armhf,
armel, i386, riscv64, ppc64el, ppc64, s390x, loong64, dan sparc64. Paket musl
tidak memiliki dependensi eksternal dan berfungsi pada versi RHEL, Fedora,
CentOS, Debian, atau Ubuntu terbaru mana pun.

- **Red Hat, Fedora, CentOS**:
  ```sh
  sudo dnf install fpm-monitor-<version>-1.x86_64.rpm
  ```
- **Debian, Ubuntu**:
  ```sh
  sudo apt install ./fpm-monitor_<version>_amd64.deb
  ```
- Pada arsitektur lain, ganti `amd64`/`x86_64` dengan nama paket yang sesuai
  (`arm64`, `armhf`, `armel`, `i386`, `riscv64`, `ppc64el`, `ppc64`, `s390x`,
  `loong64`, `sparc64`).

Untuk membangun ulang arsip dan paket secara lokal dari direktori `target/`
yang sudah ada:

```sh
mkdir -p dist/bin
for t in x86_64-unknown-linux-musl aarch64-unknown-linux-musl; do
  cp "target/$t/release/fpm-monitor" "dist/bin/fpm-monitor-$t"
done
scripts/release-artifacts.sh <version> dist/bin dist
scripts/build-packages.sh <version> dist/bin dist   # memerlukan nfpm di PATH
```

### macOS (Homebrew)

```sh
brew tap filoucrackeur/fpm-monitor
brew install fpm-monitor
```

### Docker

Image multi-arsitektur dipublikasikan di GitHub Container Registry untuk
`linux/amd64`, `linux/arm64`, `linux/ppc64le`, dan `linux/riscv64`:

```sh
docker pull ghcr.io/filoucrackeur/fpm-monitor:latest
docker run --rm --pid=host -v /etc/php-fpm.d:/etc/php-fpm.d:ro \
  -it ghcr.io/filoucrackeur/fpm-monitor:latest -t
```

`--pid=host` memungkinkan monitor membaca proses PHP-FPM dari `/proc` host;
pasang konfigurasi pool FPM Anda dengan `-v` agar pool terdeteksi (jalur `/etc`
yang umum juga dipindai).

## Penggunaan

```
fpm-monitor [OPTIONS]

Pilihan:
  -c, --config <PATH>     berkas php-fpm.conf atau direktori pool yang akan dianalisis
  -v, --verbose           Tampilkan detail setiap worker (pid, status, RSS)
      --color             Paksa warna
      --no-color          Nonaktifkan warna
  -t, --tui               Dasbor interaktif (tab, sub-tab `←`/`→`)
      --interval <SEC>    Interval penyegaran TUI (default 1)
      --watch             Dasbor web sebagai ganti tampilan CLI
      --port <PORT>       Port dasbor web (default 8471)
      --lang <LANG>       Bahasa antarmuka: en, fr, zh, ar, es, it, ja, de,
                          ru, hi, id, ko, no, sv, fi, da, el, tr, pl, uk, th, vi
                          (default: en)
      --mock              Data demo (uji lokal)
  -h, --help              Tampilkan bantuan ini
```

### Bahasa antarmuka

`--lang` menerima `en` (US, default), `fr`, `zh`, `ar`, `es`, `it`, `ja`, `de`, `ru`, `hi`, `id`, `ko`, `no`, `sv`, `fi`, `da`, `el`, `tr`, `pl`, `uk`, `th`, `vi`
(bentuk `--lang=fr` juga diterima). Ini berlaku untuk dasbor TUI serta keluaran
CLI (header, ringkasan, legenda) dan `--help`.

### Dasbor TUI

TUI memenuhi seluruh terminal (resize dinamis) dan tetap responsif: data
disegarkan di latar belakang pada interval yang ditentukan (`--interval`, default
1 dtk); bahkan jika pembacaan `/proc` lambat, rendering tetap berjalan.

| Tombol | Aksi |
| ------ | ---- |
| `1` – `4`, `Tab` | Beralih tab |
| `←` / `→` | Menavigasi sub-tab (pool/konfig) |
| `↑` / `↓` | Menggulir tampilan Pemantauan |
| `q`, `Ctrl-C` | Keluar |

### Dasbor web

`--watch` menyajikan data yang sama sebagai aplikasi web satu halaman alih-alih
mencetak tabel CLI:

```sh
fpm-monitor --watch                 # http://127.0.0.1:8471
fpm-monitor --watch --port 9000     # port khusus
fpm-monitor --watch --mock          # data demo tanpa PHP-FPM
```

Server hanya mendengarkan di antarmuka lokal, tanpa dependensi eksternal, dan
halaman mengambil `/api/state` untuk pool, detail worker, log, direktif
konfigurasi, dan 60 sampel terakhir. Data dikumpulkan di latar belakang pada
`--interval` (default 1 dtk), sehingga pemindaian lambat tidak pernah memblokir
permintaan. Empat tab adalah **Pemantauan**, **Grafik**, **Log**, dan
**Konfigurasi**; `1`–`4` dan `←`/`→` memilih tab dan sub-tab.

`--port` menerima `1`–`65535` (`--port=9000` juga berfungsi); nilai lain keluar
dengan kode `2`. Server tidak pernah membuat permintaan keluar.

## Struktur proyek

| Berkas | Peran |
| ------ | ----- |
| `src/main.rs` | CLI, opsi, orkestrasi |
| `src/config.rs` | Penemuan dan penguraian konfigurasi |
| `src/proc.rs` | Pembacaan `/proc` (worker, RSS, status, backlog TCP) |
| `src/data.rs` | Menggabungkan data menjadi baris tabel |
| `src/logs.rs` | Pembacaan log PHP dan kueri lambat |
| `src/render.rs` | Keluaran teks (tabel CLI) |
| `src/tui.rs` | Dasbor interaktif (4 tab, grafik) |
| `src/web.rs`       | Server web, pengambilan sampel, snapshot JSON        |
| `src/web/index.html` | Dasbor web satu halaman yang tertanam              |
| `src/i18n.rs` | Lokalisasi (22 bahasa, `--lang`) |
| `src/term.rs` | Deteksi warna / gaya |
| `tests/cli.rs` | Uji CLI end-to-end (`--help`, `--mock`, i18n) |
| `.github/workflows` | CI (uji, cakupan, 18 build, uji asap QEMU) |

## Pengembangan

```sh
cargo build          # build (debug)
cargo test           # uji unit + integrasi
cargo clippy --all-targets -- -D warnings
cargo fmt --check    # format
```

CI menjalankan rangkaian uji di Linux, macOS, dan Windows, pada MSRV (Rust 1.78),
menerbitkan lencana cakupan, mengompilasi silang 18 target rilis, dan menjalankan
biner arsitektur asing di bawah QEMU.

## Berkontribusi

Kontribusi sangat kami hargai! Baca [CONTRIBUTING.md](CONTRIBUTING.md) sebelum
membuka issue atau pull request, patuhi [Kode Etik](CODE_OF_CONDUCT.md) kami, dan
lihat [SUPPORT.md](SUPPORT.md) untuk pertanyaan penggunaan. Laporkan masalah
keamanan secara privat seperti dijelaskan di [SECURITY.md](SECURITY.md).

## Lisensi

[MIT](LICENSE)
