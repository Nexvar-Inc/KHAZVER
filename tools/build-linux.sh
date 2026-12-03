#!/usr/bin/env bash
set -euo pipefail

case "${1:-}" in
    '') bundles=deb ;;
    --appimage) bundles=deb,appimage ;;
    *) echo "Usage: bash tools/build-linux.sh [--appimage]" >&2; exit 2 ;;
esac

if [[ $(uname -s) != Linux || $(uname -m) != x86_64 ]]; then
    echo 'Build KHAZVER on an x86-64 Linux system.' >&2
    exit 1
fi

project=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
cd -- "$project"
export CARGO_TARGET_DIR
CARGO_TARGET_DIR=$(realpath -m -- "${CARGO_TARGET_DIR:-$project/src-tauri/target}")

cloudflared_version=2026.11.2
cloudflared_sha256=56f13335143ec0e22772963290683a84a04114a35ec64cbc794a4d39ff9bb8cf
sidecars=src-tauri/sidecars
mkdir -p "$sidecars"
download=$(mktemp -d)
trap 'rm -f -- "$download/cloudflared" "$download/LICENSE"; rmdir -- "$download"' EXIT
if ! printf '%s  %s\n' "$cloudflared_sha256" "$sidecars/cloudflared" | sha256sum -c --status 2>/dev/null; then
    curl --fail --silent --show-error --location --retry 2 \
        "https://github.com/cloudflare/cloudflared/releases/download/$cloudflared_version/cloudflared-linux-amd64" \
        --output "$download/cloudflared"
    printf '%s  %s\n' "$cloudflared_sha256" "$download/cloudflared" | sha256sum -c
    install -m 0755 "$download/cloudflared" "$sidecars/cloudflared"
fi
chmod 0755 "$sidecars/cloudflared"
if [[ ! -s "$sidecars/cloudflared-LICENSE.txt" ]]; then
    curl --fail --silent --show-error --location --retry 2 \
        "https://raw.githubusercontent.com/cloudflare/cloudflared/$cloudflared_version/LICENSE" \
        --output "$download/LICENSE"
    install -m 0644 "$download/LICENSE" "$sidecars/cloudflared-LICENSE.txt"
fi

pnpm install --frozen-lockfile
pnpm bundle --ci --bundles "$bundles" -- --locked

version=$(node -p "require('./package.json').version")
release=$(node -p "require('./package.json').releaseName + '_' + require('./package.json').releaseVersion")
bundle="$CARGO_TARGET_DIR/release/bundle"
mkdir -p release
install -m 0644 "$bundle/deb/KHAZVER_${version}_amd64.deb" "release/${release}_linux_amd64.deb"
if [[ "$bundles" == deb,appimage ]]; then
    install -m 0755 "$bundle/appimage/KHAZVER_${version}_amd64.AppImage" "release/${release}_linux_x86_64.AppImage"
fi
