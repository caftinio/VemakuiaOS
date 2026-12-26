#!/bin/bash
# Runs the full ThanksOS test suite inside a Debian 13 (Trixie) container.
# All workspace crates are tested. No crate and no test is skipped.
set -euo pipefail

export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y --no-install-recommends \
  build-essential curl ca-certificates git clang llvm bpftool pkg-config \
  dpkg-dev python3 python3-pil python3-gi gir1.2-gdkpixbuf-2.0 \
  librsvg2-common x11-apps x11-utils x11-xserver-utils gtk-update-icon-cache \
  libgtk-3-0 libgtk-4-1 libx11-6 libxcb1 libwayland-client0 \
  zstd xz-utils unzip tar zip p7zip-full squashfs-tools fdisk \
  xvfb xauth xdotool dbus-daemon \
  fonts-liberation fonts-croscore fonts-dejavu-core \
  fonts-noto-core fonts-noto-ui-core fonts-noto-color-emoji fonts-noto-cjk

# Several tests require an unprivileged user.
useradd -m -s /bin/bash builder
chown -R builder:builder /work

# Language packs (Ukrainian, German, etc.) come from data/locales.
mkdir -p /usr/share/thanksos/locales
cp /work/data/locales/*.thanksoslang /usr/share/thanksos/locales/

# Rust toolchain for the test user.
su builder -c 'curl --proto "=https" --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable'

su builder -c '
  export HOME=/home/builder
  export PATH=/home/builder/.cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
  export THANKSOS_LOCALE_PACKS_DIR=/work/data/locales
  export LANG=C.UTF-8
  cd /work
  cargo build --locked --workspace
  cargo test --locked --workspace --no-fail-fast -- --test-threads=2 2>&1 | tee test-out/cargo-test.log
  exit ${PIPESTATUS[0]}
'
