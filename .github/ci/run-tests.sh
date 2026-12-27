#!/bin/bash
# Runs the full ThanksOS test suite inside a Debian 13 (Trixie) container.
# All workspace crates are tested in named categories. No crate and no test
# is skipped. Every workspace crate must be in exactly one category.
# The run stops at the first failing test binary and prints only that problem.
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
cp /work/data/locales/*.thanksoslang /usr/share/thanksos/locales/ 2>/dev/null || true

# Rust toolchain for the test user.
su builder -c 'curl --proto "=https" --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable'

su builder -c '
  export HOME=/home/builder
  export PATH=/home/builder/.cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
  export THANKSOS_LOCALE_PACKS_DIR=/work/data/locales
  export LANG=C.UTF-8
  cd /work
  mkdir -p test-out
  rm -f test-out/summary.md test-out/annotation.json test-out/cargo-build.log test-out/cargo-testbuild.log test-out/cargo-test.log test-out/categories.tsv

  # Check that every workspace crate is in exactly one test category.
  python3 .github/ci/test_categories.py check

  # Build all normal binaries. Some tests call the built debug binary.
  # Stop on the first build error.
  set +e
  cargo build --locked --workspace > test-out/cargo-build.log 2>&1
  bst=$?
  set -e
  if [ "$bst" -ne 0 ]; then
    python3 .github/ci/test_categories.py init test-out/categories.tsv
    python3 .github/ci/summarize.py test-out/cargo-build.log build
    exit "$bst"
  fi

  # Build all test binaries. Stop on the first build error.
  set +e
  cargo test --locked --workspace --no-run > test-out/cargo-testbuild.log 2>&1
  tst=$?
  set -e
  if [ "$tst" -ne 0 ]; then
    python3 .github/ci/test_categories.py init test-out/categories.tsv
    python3 .github/ci/summarize.py test-out/cargo-testbuild.log build
    exit "$tst"
  fi

  # Run the test categories in order. Cargo stops after the first failing
  # test binary. Do not pass --no-fail-fast: we want only the first problem.
  : > test-out/cargo-test.log
  python3 .github/ci/test_categories.py init test-out/categories.tsv
  for cat in $(python3 .github/ci/test_categories.py names); do
    pkgs=$(python3 .github/ci/test_categories.py packages "$cat")
    echo "=== CATEGORY: $cat ===" >> test-out/cargo-test.log
    set +e
    cargo test --locked $pkgs -- --test-threads=2 >> test-out/cargo-test.log 2>&1
    st=$?
    set -e
    if [ "$st" -ne 0 ]; then
      python3 .github/ci/test_categories.py mark test-out/categories.tsv "$cat" failed
      python3 .github/ci/summarize.py test-out/cargo-test.log test
      exit "$st"
    fi
    python3 .github/ci/test_categories.py mark test-out/categories.tsv "$cat" passed
  done
  python3 .github/ci/summarize.py test-out/cargo-test.log test
'
