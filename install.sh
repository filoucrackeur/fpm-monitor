#!/bin/sh
# Install the fpm-monitor executable on Linux and macOS.
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/filoucrackeur/fpm-monitor/main/install.sh | sh
#   ./install.sh --bin target/release/fpm-monitor
#   ./install.sh --version 1.10.0 --dir "$HOME/.local/bin"
#
# The script detects the operating system and CPU architecture, then installs
# the matching release binary (or a local one given with --bin) as
# "fpm-monitor" in a directory that is already on PATH:
#
#   Linux  -> /usr/local/bin
#   macOS  -> $(brew --prefix)/bin when Homebrew is installed,
#             /usr/local/bin otherwise
#
# Windows users should run install.ps1 in PowerShell instead.

set -eu

REPO="filoucrackeur/fpm-monitor"
PROGRAM="fpm-monitor"

VERSION="latest"
BIN=""
DEST_DIR=""
USE_SUDO=1
ACTION="install"

err() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

info() {
  printf '%s\n' "$*"
}

usage() {
  cat <<EOF
Install $PROGRAM on Linux and macOS.

Usage: $0 [options]

Options:
  -b, --bin PATH       Install this local binary instead of downloading one.
  -d, --dir DIR        Install into DIR instead of the platform default.
  -v, --version TAG    Release to download (default: latest).
                       Accepts "1.10.0" or "v1.10.0".
      --no-sudo        Never use sudo; fail if DIR is not writable.
  -u, --uninstall      Remove the installed $PROGRAM binary.
  -h, --help           Show this help and exit.

Defaults:
  Linux  /usr/local/bin
  macOS  \$(brew --prefix)/bin when Homebrew is installed, else /usr/local/bin

Examples:
  $0
  $0 --bin target/release/$PROGRAM
  $0 --version 1.10.0 --dir "\$HOME/.local/bin"
  $0 --uninstall
EOF
  exit 0
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    -b|--bin)
      [ "$#" -ge 2 ] || err "missing value for $1"
      BIN="$2"
      shift 2
      ;;
    --bin=*)
      BIN="${1#*=}"
      shift
      ;;
    -d|--dir)
      [ "$#" -ge 2 ] || err "missing value for $1"
      DEST_DIR="$2"
      shift 2
      ;;
    --dir=*)
      DEST_DIR="${1#*=}"
      shift
      ;;
    -v|--version)
      [ "$#" -ge 2 ] || err "missing value for $1"
      VERSION="$2"
      shift 2
      ;;
    --version=*)
      VERSION="${1#*=}"
      shift
      ;;
    --no-sudo)
      USE_SUDO=0
      shift
      ;;
    -u|--uninstall)
      ACTION="uninstall"
      shift
      ;;
    -h|--help)
      usage
      ;;
    *)
      err "unknown option: $1 (try --help)"
      ;;
  esac
done

expand_home() {
  case "$1" in
    "~") printf '%s\n' "$HOME" ;;
    "~/"*) printf '%s\n' "$HOME/${1#~/}" ;;
    *) printf '%s\n' "$1" ;;
  esac
}

uname_s="$(uname -s)"
case "$uname_s" in
  Linux) OS="linux" ;;
  Darwin) OS="macos" ;;
  FreeBSD|OpenBSD|NetBSD|DragonFly) OS="bsd" ;;
  MINGW*|MSYS*|CYGWIN*)
    err "Windows detected: run install.ps1 in PowerShell instead"
    ;;
  *)
    err "unsupported operating system: $uname_s"
    ;;
esac

uname_m="$(uname -m)"
case "$uname_m" in
  x86_64|amd64) ARCH="x86_64" ;;
  aarch64|arm64) ARCH="aarch64" ;;
  armv7l|armv7*) ARCH="armv7" ;;
  armv6l|armv6*) ARCH="arm" ;;
  armv5te*|armv5*) ARCH="armv5te" ;;
  i586) ARCH="i586" ;;
  i386|i486|i686) ARCH="i686" ;;
  riscv64) ARCH="riscv64gc" ;;
  ppc64le|powerpc64le) ARCH="powerpc64le" ;;
  ppc64|powerpc64) ARCH="powerpc64" ;;
  s390x) ARCH="s390x" ;;
  loongarch64|loong64) ARCH="loongarch64" ;;
  sparc64) ARCH="sparc64" ;;
  *)
    err "unsupported CPU architecture: $uname_m"
    ;;
esac

TARGET=""
case "$OS" in
  linux)
    case "$ARCH" in
      armv7) TARGET="armv7-unknown-linux-musleabihf" ;;
      arm) TARGET="arm-unknown-linux-musleabihf" ;;
      armv5te) TARGET="armv5te-unknown-linux-musleabi" ;;
      s390x|loongarch64|sparc64) TARGET="$ARCH-unknown-linux-gnu" ;;
      *) TARGET="$ARCH-unknown-linux-musl" ;;
    esac
    ;;
  macos)
    case "$ARCH" in
      x86_64|aarch64) TARGET="$ARCH-apple-darwin" ;;
      *) err "no prebuilt macOS binary for $uname_m; build from source and use --bin" ;;
    esac
    ;;
  bsd)
    TARGET=""
    ;;
esac

if [ -n "$DEST_DIR" ]; then
  DEST_DIR="$(expand_home "$DEST_DIR")"
elif [ "$OS" = "macos" ] && command -v brew >/dev/null 2>&1; then
  brew_prefix="$(brew --prefix 2>/dev/null || true)"
  if [ -n "$brew_prefix" ]; then
    DEST_DIR="$brew_prefix/bin"
  else
    DEST_DIR="/usr/local/bin"
  fi
else
  DEST_DIR="/usr/local/bin"
fi

remove_file() {
  file="$1"
  if [ -w "$(dirname "$file")" ]; then
    rm -f "$file"
  elif [ "$USE_SUDO" -eq 1 ] && command -v sudo >/dev/null 2>&1; then
    sudo rm -f "$file"
  else
    err "cannot remove $file (permission denied); re-run with sudo"
  fi
}

if [ "$ACTION" = "uninstall" ]; then
  file="$DEST_DIR/$PROGRAM"
  if [ ! -e "$file" ]; then
    info "$file is not installed"
    exit 0
  fi
  remove_file "$file"
  info "removed $file"
  exit 0
fi

TMPDIR_INSTALL=""
cleanup() {
  if [ -n "$TMPDIR_INSTALL" ]; then
    rm -rf "$TMPDIR_INSTALL"
  fi
}
trap cleanup EXIT HUP INT TERM

download() {
  url="$1"
  out="$2"
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL "$url" -o "$out"
  elif command -v wget >/dev/null 2>&1; then
    wget -qO "$out" "$url"
  else
    err "curl or wget is required to download $PROGRAM"
  fi
}

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  elif command -v openssl >/dev/null 2>&1; then
    openssl dgst -sha256 "$1" | awk '{print $NF}'
  else
    return 1
  fi
}

install_binary() {
  src="$1"
  dir="$2"
  file="$dir/$PROGRAM"

  if mkdir -p "$dir" 2>/dev/null && [ -w "$dir" ]; then
    if command -v install >/dev/null 2>&1; then
      install -m 0755 "$src" "$file"
    else
      cp "$src" "$file"
      chmod 0755 "$file"
    fi
  elif [ "$USE_SUDO" -eq 1 ] && command -v sudo >/dev/null 2>&1; then
    info "installing to $dir (sudo required)"
    sudo mkdir -p "$dir"
    if command -v install >/dev/null 2>&1; then
      sudo install -m 0755 "$src" "$file"
    else
      sudo cp "$src" "$file"
      sudo chmod 0755 "$file"
    fi
  else
    err "cannot write to $dir; re-run with sudo or choose another --dir"
  fi
}

if [ -n "$BIN" ]; then
  BIN="$(expand_home "$BIN")"
  [ -f "$BIN" ] || err "binary not found: $BIN"
  SRC="$BIN"
  info "using local binary: $SRC"
elif [ -f "target/release/$PROGRAM" ]; then
  SRC="target/release/$PROGRAM"
  info "using local build: $SRC"
else
  [ -n "$TARGET" ] || err "no prebuilt binary for $uname_s/$uname_m; build from source and use --bin"

  case "$VERSION" in
    ""|latest) BASE="https://github.com/$REPO/releases/latest/download" ;;
    v*) BASE="https://github.com/$REPO/releases/download/$VERSION" ;;
    *) BASE="https://github.com/$REPO/releases/download/v$VERSION" ;;
  esac

  ASSET="$PROGRAM-$TARGET"
  TMPDIR_INSTALL="$(mktemp -d 2>/dev/null || mktemp -d -t fpm-monitor)" ||
    err "cannot create a temporary directory"

  info "downloading $ASSET ..."
  download "$BASE/$ASSET" "$TMPDIR_INSTALL/$ASSET" ||
    err "download failed: $BASE/$ASSET"

  if download "$BASE/SHA256SUMS" "$TMPDIR_INSTALL/SHA256SUMS" 2>/dev/null; then
    expected="$(awk -v name="$ASSET" '{
      file = $2
      sub(/^\*/, "", file)
      sub(/^\.\//, "", file)
      if (file == name) { print $1; exit }
    }' "$TMPDIR_INSTALL/SHA256SUMS")"
    if [ -n "$expected" ]; then
      actual="$(sha256_file "$TMPDIR_INSTALL/$ASSET")" ||
        err "no SHA-256 tool found (sha256sum, shasum or openssl)"
      [ "$actual" = "$expected" ] || err "checksum mismatch for $ASSET"
      info "checksum verified"
    else
      info "warning: $ASSET is not listed in SHA256SUMS, skipping verification"
    fi
  else
    info "warning: could not download SHA256SUMS, skipping verification"
  fi

  SRC="$TMPDIR_INSTALL/$ASSET"
fi

install_binary "$SRC" "$DEST_DIR"

case ":$PATH:" in
  *":$DEST_DIR:"*) ;;
  *) info "note: add $DEST_DIR to your PATH to run $PROGRAM from anywhere" ;;
esac

info "installed $DEST_DIR/$PROGRAM"
"$DEST_DIR/$PROGRAM" --version 2>/dev/null || true
