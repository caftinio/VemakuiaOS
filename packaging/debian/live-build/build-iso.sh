#!/usr/bin/env bash
# Build the VemakuiaOS Debian 13 (Trixie) UEFI-only ISO via live-build.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DEBIAN_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
DEBS_DIR="$DEBIAN_DIR/out/debs"
VERSION="${VERSION:-0.1.0-alpha}"
OUT_ISO="$DEBIAN_DIR/out/vemakuiaos-${VERSION}-debian13-amd64.iso"

if [[ "$(id -u)" -ne 0 ]]; then
    echo "error: live-build requires root (run with sudo)" >&2
    exit 1
fi

command -v lb >/dev/null 2>&1 || {
    echo "error: 'lb' (live-build) is not installed (sudo apt install live-build)" >&2
    exit 1
}

if [[ ! -d "$DEBS_DIR" ]] || [[ -z "$(ls -A "$DEBS_DIR"/*.deb 2>/dev/null)" ]]; then
    echo "error: no .deb files in $DEBS_DIR; run ../build-debs.sh first" >&2
    exit 1
fi

cd "$SCRIPT_DIR"
mkdir -p config/packages.chroot
rm -f config/packages.chroot/*.deb
cp -a "$DEBS_DIR"/*.deb config/packages.chroot/
chmod +x config/hooks/live/0100-vemakuia-live.hook.chroot

lb clean --purge || true
lb config \
    --distribution trixie \
    --architectures amd64 \
    --archive-areas "main contrib non-free non-free-firmware" \
    --binary-images iso-hybrid \
    --bootloaders grub-efi \
    --debian-installer none \
    --memtest none \
    --apt-recommends false \
    --iso-application "VemakuiaOS" \
    --iso-volume "VEMAKUIAOS_${VERSION//./_}" \
    --bootappend-live "boot=live components quiet splash"

lb build

BUILT_ISO="$(ls -1 live-image-amd64.hybrid.iso 2>/dev/null | head -n 1 || true)"
if [[ -z "$BUILT_ISO" ]]; then
    echo "error: live-build finished but live-image-amd64.hybrid.iso was not found" >&2
    exit 1
fi
mv -f "$BUILT_ISO" "$OUT_ISO"
echo "==> Built Debian 13 ISO: $OUT_ISO"
