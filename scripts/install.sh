#!/usr/bin/env bash
# Install the General Bots Vibe CLI from release assets.
set -euo pipefail

REPO="${VIBE_REPO:-generalbots/botcoder}"
INSTALL_DIR="${VIBE_INSTALL_DIR:-$HOME/.local/bin}"
VERSION="latest"

usage() {
  cat <<'EOF'
Usage: install.sh [--version <x.y.z>] [--dir <path>]

Environment:
  VIBE_INSTALL_DIR   destination (default ~/.local/bin)
  VIBE_BASE_URL      mirror/download base for offline testing
  VIBE_REPO          GitHub repo (default generalbots/botcoder)
EOF
}

while [ $# -gt 0 ]; do
  case "$1" in
    --version) VERSION="${2:?missing version}"; shift 2 ;;
    --dir) INSTALL_DIR="${2:?missing directory}"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "unknown argument: $1" >&2; usage; exit 2 ;;
  esac
done

if [ "$(id -u)" -eq 0 ]; then
  echo "refusing to install as root; run as your user" >&2
  exit 1
fi

os="$(uname -s | tr '[:upper:]' '[:lower:]')"
arch="$(uname -m)"
case "$os" in
  linux) os="unknown-linux-gnu" ;;
  darwin) os="apple-darwin" ;;
  *) echo "unsupported OS: $os" >&2; exit 1 ;;
esac
case "$arch" in
  x86_64|amd64) arch="x86_64" ;;
  arm64|aarch64) arch="aarch64" ;;
  *) echo "unsupported architecture: $arch" >&2; exit 1 ;;
esac

target="${arch}-${os}"
asset="vibe-${VERSION}-${target}.tar.gz"
if [ -n "${VIBE_BASE_URL:-}" ]; then
  base="${VIBE_BASE_URL%/}"
elif [ "$VERSION" = "latest" ]; then
  base="https://github.com/${REPO}/releases/latest/download"
else
  base="https://github.com/${REPO}/releases/download/v${VERSION}"
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

echo "downloading ${asset}"
curl -fL --retry 3 -o "${work}/${asset}" "${base}/${asset}"
curl -fL --retry 3 -o "${work}/SHA256SUMS" "${base}/SHA256SUMS"

expected="$(grep " ${asset}\$" "${work}/SHA256SUMS" | awk '{print $1}')"
if [ -z "$expected" ]; then
  echo "checksum entry for ${asset} not found" >&2
  exit 1
fi
actual="$(sha256sum "${work}/${asset}" | awk '{print $1}')"
if [ "$expected" != "$actual" ]; then
  echo "checksum mismatch for ${asset}" >&2
  exit 1
fi

tar -xzf "${work}/${asset}" -C "$work"
binary="$(find "$work" -type f -name vibe -print -quit)"
if [ -z "$binary" ]; then
  echo "archive does not contain a vibe binary" >&2
  exit 1
fi
mkdir -p "$INSTALL_DIR"
install -m 0755 "$binary" "${INSTALL_DIR}/vibe"

echo "installed $("${INSTALL_DIR}/vibe" --version) to ${INSTALL_DIR}"
case ":$PATH:" in
  *":${INSTALL_DIR}:"*) ;;
  *) echo "add ${INSTALL_DIR} to PATH to run 'vibe'" ;;
esac
