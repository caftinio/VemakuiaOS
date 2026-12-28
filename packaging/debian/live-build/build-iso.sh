#!/usr/bin/env bash
# Build the ThanksOS Debian 13 (Trixie) UEFI-only ISO via live-build.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DEBIAN_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
DEBS_DIR="$DEBIAN_DIR/out/debs"
VERSION="${VERSION:-0.1.0-alpha}"
# network (default): small live medium that downloads Debian from the official mirror.
# offline: full ISO with the whole desktop inside (kept as a fallback).
ISO_MODE="${THANKSOS_ISO_MODE:-network}"
OUT_ISO="$DEBIAN_DIR/out/thanksos-${VERSION}-debian13-amd64.iso"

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
mkdir -p config/packages.chroot config/includes.binary/pool config/includes.chroot/usr/share/thanksos-live
rm -f config/packages.chroot/*.deb config/includes.binary/pool/*.deb
cp -a "$DEBS_DIR"/*.deb config/packages.chroot/
# The installer pool stays outside the live system: the target installs these from /pool.
cp -a "$DEBS_DIR"/*.deb config/includes.binary/pool/
NET_MARKER="config/includes.chroot/usr/share/thanksos-live/network-install"
if [[ "$ISO_MODE" == "network" ]]; then
    : > "$NET_MARKER"
else
    rm -f "$NET_MARKER"
    # Fallback: build the full offline live system with the old package list.
    cp -f config/package-lists/offline.list.chroot config/package-lists/offline.list.chroot.tmp
    cp -f config/package-lists/thanksos.list.chroot config/package-lists/thanksos.list.chroot.net.tmp
    cp -f config/package-lists/offline.list.chroot config/package-lists/thanksos.list.chroot
    restore_lists() {
        mv -f config/package-lists/thanksos.list.chroot.net.tmp config/package-lists/thanksos.list.chroot
        rm -f config/package-lists/offline.list.chroot.tmp
    }
    trap restore_lists EXIT
fi
chmod +x config/hooks/live/0100-thanksos-live.hook.chroot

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
    --iso-application "ThanksOS" \
    --iso-volume "THANKSOS_${VERSION//./_}" \
    --bootappend-live "boot=live components quiet splash"

lb build

BUILT_ISO="$(ls -1 live-image-amd64.hybrid.iso 2>/dev/null | head -n 1 || true)"
if [[ -z "$BUILT_ISO" ]]; then
    echo "error: live-build finished but live-image-amd64.hybrid.iso was not found" >&2
    exit 1
fi
mv -f "$BUILT_ISO" "$OUT_ISO"
echo "==> Built Debian 13 $ISO_MODE ISO: $OUT_ISO"
