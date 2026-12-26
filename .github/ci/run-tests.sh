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
  set +e
  cargo test --locked --workspace --no-fail-fast -- --test-threads=2 > test-out/cargo-test.log 2>&1
  st=$?
  set -e
  python3 - <<'PY'
import re
s = open("test-out/cargo-test.log", errors="replace").read()
s = re.sub(r"\x1b\[[0-9;]*m", "", s)
lines = s.splitlines()
out = []
res = [l.strip() for l in lines if "test result:" in l]
out.append("test binaries: %d, failed: %d" % (len(res), sum("FAILED" in r for r in res)))
for r in res:
    if "FAILED" in r:
        out.append(r)
i = 0
while i < len(lines):
    l = lines[i]
    if l.startswith("---- ") and l.endswith(" stdout ----"):
        out.append("")
        out.append(l)
        j = i + 1
        while j < len(lines) and not lines[j].startswith(("---- ", "failures:")):
            if lines[j].strip():
                out.append("  " + lines[j][:400])
            j += 1
        i = j
        continue
    if l.startswith("error") or l.startswith("warning:"):
        out.append(l[:400])
    i += 1
print("\n".join(out[:2000]))
PY
  exit $st
'
