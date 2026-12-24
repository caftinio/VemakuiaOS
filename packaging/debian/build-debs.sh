#!/usr/bin/env bash
# Build all VemakuiaOS Debian (.deb) packages into packaging/debian/out/debs/.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
PKG_SRC="$SCRIPT_DIR/packages"
ASSET_SRC="$REPO_ROOT/packaging/assets"
OUT_ROOT="$SCRIPT_DIR/out"
STAGE="$OUT_ROOT/stage"
DEBS_OUT="$OUT_ROOT/debs"
VERSION="${VERSION:-0.1.0-alpha}"
ARCH="amd64"

SKIP_BUILD=0
if [[ "${1:-}" == "--skip-build" ]]; then
    SKIP_BUILD=1
fi

for tool in dpkg-deb python3; do
    command -v "$tool" >/dev/null 2>&1 || {
        echo "error: missing required tool '$tool'" >&2
        exit 1
    }
done
python3 - <<'PY'
import importlib.util, sys
missing = []
if importlib.util.find_spec("PIL") is None:
    missing.append("python3-pil")
try:
    import gi
    gi.require_version("GdkPixbuf", "2.0")
except Exception:
    missing.append("python3-gi gir1.2-gdkpixbuf-2.0")
if missing:
    print("error: missing Python build deps for asset packages:", ", ".join(missing), file=sys.stderr)
    sys.exit(1)
PY

if [[ "$SKIP_BUILD" -eq 0 ]]; then
    for tool in cargo clang bpftool; do
        command -v "$tool" >/dev/null 2>&1 || {
            echo "error: missing build tool '$tool' (or pass --skip-build if target/release is built)" >&2
            exit 1
        }
    done
    echo "==> Building VemakuiaOS Rust workspace (--release, --locked)..."
    # --locked: use the exact versions in Cargo.lock. If this fails, Cargo.lock
    # is out of date; update it on purpose, then commit the change.
    (cd "$REPO_ROOT" && cargo build -q --message-format=short --release --workspace --locked)
fi

BIN_DIR="$REPO_ROOT/target/release"
for req in vemakuia-shell-bin vemakuia-wm vemakuia-sessiond vemakuia-dm vemakuia-helperd vemakuia-snapshot vemakuia-setup vemakuia-bootctl vemakuia-splash; do
    if [[ ! -x "$BIN_DIR/$req" ]]; then
        echo "error: expected binary missing: $BIN_DIR/$req" >&2
        exit 1
    fi
done

rm -rf "$STAGE" "$DEBS_OUT"
mkdir -p "$STAGE" "$DEBS_OUT"

fix_deb_perms() {
    local dir="$1"
    if [[ -d "$dir/DEBIAN" ]]; then
        chmod 0755 "$dir/DEBIAN"
        find "$dir/DEBIAN" -type f -exec chmod 0644 {} +
        for s in preinst postinst prerm postrm config; do
            if [[ -f "$dir/DEBIAN/$s" ]]; then
                chmod 0755 "$dir/DEBIAN/$s"
            fi
        done
    fi
}

echo "==> Staging vemakuia-shell-rs_${VERSION}_${ARCH}.deb..."
SHELL_STAGE="$STAGE/vemakuia-shell-rs"
mkdir -p \
    "$SHELL_STAGE/DEBIAN" \
    "$SHELL_STAGE/usr/lib/vemakuia-os" \
    "$SHELL_STAGE/usr/bin" \
    "$SHELL_STAGE/usr/libexec/vemakuia" \
    "$SHELL_STAGE/usr/share/vemakuia/locales" \
    "$SHELL_STAGE/usr/share/vemakuia/settings/settingsicons" \
    "$SHELL_STAGE/usr/share/xsessions" \
    "$SHELL_STAGE/usr/share/xgreeters" \
    "$SHELL_STAGE/usr/share/applications" \
    "$SHELL_STAGE/usr/lib/systemd/system" \
    "$SHELL_STAGE/usr/share/dbus-1/system-services" \
    "$SHELL_STAGE/usr/share/dbus-1/system.d" \
    "$SHELL_STAGE/usr/share/polkit-1/actions" \
    "$SHELL_STAGE/etc/pam.d" \
    "$SHELL_STAGE/etc/skel/.config/autostart" \
    "$SHELL_STAGE/etc/systemd/journald.conf.d" \
    "$SHELL_STAGE/etc/environment.d" \
    "$SHELL_STAGE/etc/vemakuia-dm/vemakuia-dm.conf.d" \
    "$SHELL_STAGE/usr/lib/udev/rules.d"

install -m 0755 "$BIN_DIR/vemakuia-shell-bin" "$SHELL_STAGE/usr/lib/vemakuia-os/vemakuia-shell-bin"
install -m 0755 "$BIN_DIR/vemakuia-wm" "$SHELL_STAGE/usr/bin/vemakuia-wm"
install -m 0755 "$BIN_DIR/vemakuia-sessiond" "$SHELL_STAGE/usr/bin/vemakuia-sessiond"
install -m 0755 "$BIN_DIR/vemakuia-dm" "$SHELL_STAGE/usr/libexec/vemakuia/vemakuia-dm"
install -m 0755 "$BIN_DIR/vemakuia-helperd" "$SHELL_STAGE/usr/libexec/vemakuia/vemakuia-helperd"
install -m 0755 "$BIN_DIR/vemakuia-snapshot" "$SHELL_STAGE/usr/libexec/vemakuia/vemakuia-snapshot"
install -m 0755 "$BIN_DIR/vemakuia-bootctl" "$SHELL_STAGE/usr/libexec/vemakuia/vemakuia-bootctl"
install -m 0755 "$BIN_DIR/vemakuia-splash" "$SHELL_STAGE/usr/libexec/vemakuia/vemakuia-splash"

"$BIN_DIR/vemakuia-shell-bin" --install-symlinks "$SHELL_STAGE/usr/bin" --target /usr/lib/vemakuia-os/vemakuia-shell-bin
cp -a "$REPO_ROOT/data/locales/"*.vemakuialang "$SHELL_STAGE/usr/share/vemakuia/locales/"
cp -a "$REPO_ROOT/data/settingsicons/"* "$SHELL_STAGE/usr/share/vemakuia/settings/settingsicons/"

install -m 0644 "$REPO_ROOT/apps/vemakuia-archive-rs/data/vemakuia-archive.desktop" "$SHELL_STAGE/usr/share/applications/"
install -m 0644 "$REPO_ROOT/data/applications/"*.desktop "$SHELL_STAGE/usr/share/applications/"
mkdir -p "$SHELL_STAGE/usr/libexec/vemakuia"
cat > "$SHELL_STAGE/usr/libexec/vemakuia/vemakuia-gpu-firstboot" <<'EOF'
#!/bin/sh
# VemakuiaOS hardware setup: gpu-manager first-boot and boot quirks wrapper.
exec /usr/bin/vemakuia-hwsetup --firstboot "$@"
EOF
chmod 0755 "$SHELL_STAGE/usr/libexec/vemakuia/vemakuia-gpu-firstboot"
install -m 0644 "$REPO_ROOT/apps/vemakuia-dm-rs/data/systemd/vemakuia-dm.service" "$SHELL_STAGE/usr/lib/systemd/system/"
cp -a "$REPO_ROOT/apps/vemakuia-dm-rs/data/pam.d/"* "$SHELL_STAGE/etc/pam.d/"
install -m 0644 "$REPO_ROOT/apps/vemakuia-lockscreen-rs/data/pam/vemakuia-lockscreen" "$SHELL_STAGE/etc/pam.d/vemakuia-lockscreen"

cat > "$SHELL_STAGE/etc/vemakuia-dm/vemakuia-dm.conf" <<'EOF'
[Seat:*]
user-session=vemakuia-rust
greeter-session=vemakuia-greeter
greeter-user=_vemakuia-dm
EOF

cat > "$SHELL_STAGE/usr/share/xsessions/vemakuia-rust.desktop" <<'EOF'
[Desktop Entry]
Name=VemakuiaOS
Comment=VemakuiaOS Pure-Rust X11 Desktop
Exec=/usr/bin/vemakuia-sessiond --start
Type=Application
DesktopNames=VEMAKUIA
EOF
cp "$SHELL_STAGE/usr/share/xsessions/vemakuia-rust.desktop" "$SHELL_STAGE/usr/share/xsessions/vemakuia.desktop"

cat > "$SHELL_STAGE/usr/share/xgreeters/vemakuia-greeter.desktop" <<'EOF'
[Desktop Entry]
Name=VemakuiaOS Greeter
Comment=VemakuiaOS Native Login Screen
Exec=/usr/bin/vemakuia-greeter
Type=Application
EOF

cp -a "$REPO_ROOT/data/fastboot/package/etc/"* "$SHELL_STAGE/etc/" 2>/dev/null || true
cp -a "$REPO_ROOT/data/fastboot/package/usr/"* "$SHELL_STAGE/usr/" 2>/dev/null || true
cp "$REPO_ROOT/data/fastboot/package/DEBIAN/triggers" "$SHELL_STAGE/DEBIAN/triggers"

cp -a "$REPO_ROOT/apps/vemakuia-helperd-rs/data/dbus/"*.service "$SHELL_STAGE/usr/share/dbus-1/system-services/"
cp -a "$REPO_ROOT/apps/vemakuia-helperd-rs/data/memory/"*.service "$SHELL_STAGE/usr/share/dbus-1/system-services/"
cp -a "$REPO_ROOT/apps/vemakuia-helperd-rs/data/memory/"*.conf "$SHELL_STAGE/usr/share/dbus-1/system.d/"
for svc_file in "$REPO_ROOT/apps/vemakuia-helperd-rs/data/dbus/"*.service; do
    bus_name="$(basename "$svc_file" .service)"
    cat > "$SHELL_STAGE/usr/share/dbus-1/system.d/${bus_name}.conf" <<DBUSEOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-BUS Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <policy user="root">
    <allow own="${bus_name}"/>
    <allow send_destination="${bus_name}"/>
  </policy>
  <policy context="default">
    <allow send_destination="${bus_name}" send_interface="${bus_name}"/>
    <allow send_destination="${bus_name}" send_interface="org.freedesktop.DBus.Introspectable"/>
    <allow send_destination="${bus_name}" send_interface="org.freedesktop.DBus.Peer"/>
  </policy>
</busconfig>
DBUSEOF
done
cp -a "$REPO_ROOT/apps/vemakuia-helperd-rs/data/firewall/"*.policy "$SHELL_STAGE/usr/share/polkit-1/actions/"
cp -a "$REPO_ROOT/apps/vemakuia-helperd-rs/data/install/"*.policy "$SHELL_STAGE/usr/share/polkit-1/actions/"
cp -a "$REPO_ROOT/apps/vemakuia-helperd-rs/data/memory/"*.policy "$SHELL_STAGE/usr/share/polkit-1/actions/"
cp -a "$REPO_ROOT/apps/vemakuia-helperd-rs/data/polkit/"*.policy "$SHELL_STAGE/usr/share/polkit-1/actions/"
cp -a "$REPO_ROOT/apps/vemakuia-helperd-rs/data/snapshot/usr/share/polkit-1/actions/"*.policy "$SHELL_STAGE/usr/share/polkit-1/actions/"
cp -a "$REPO_ROOT/apps/vemakuia-helperd-rs/data/systemd/"*.service "$SHELL_STAGE/usr/lib/systemd/system/"
cp -a "$REPO_ROOT/apps/vemakuia-helperd-rs/data/firewall/"*.service "$SHELL_STAGE/usr/lib/systemd/system/"

cat > "$SHELL_STAGE/etc/systemd/journald.conf.d/10-vemakuia-ram.conf" <<'EOF'
[Journal]
RuntimeMaxUse=16M
SystemMaxUse=64M
EOF

cat > "$SHELL_STAGE/etc/environment.d/10-vemakuia-ram.conf" <<'EOF'
MALLOC_ARENA_MAX=2
EOF

for opt_svc in vemakuia-searchd vemakuia-clipboard vemakuia-alttab; do
    cat > "$SHELL_STAGE/etc/skel/.config/autostart/${opt_svc}.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=${opt_svc}
Hidden=true
EOF
done

cat > "$SHELL_STAGE/DEBIAN/control" <<EOF
Package: vemakuia-shell-rs
Version: ${VERSION}
Architecture: ${ARCH}
Maintainer: VemakuiaOS <vemakuiaos@localhost>
Depends: libc6, libgcc-s1, libfreetype6, libfontconfig1, libxcursor1, libzstd1, dbus, polkitd | policykit-1
Section: x11
Priority: optional
Description: VemakuiaOS Pure-Rust desktop shell, window manager, and display manager
 Multi-call desktop shell binary plus standalone X11 window manager,
 display manager, session supervisor, and system helper daemon.
EOF

cat > "$SHELL_STAGE/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = "triggered" ]; then
    if [ -e /etc/vemakuia/boot.toml ] && [ -x /usr/libexec/vemakuia/vemakuia-bootctl ]; then
        /usr/libexec/vemakuia/vemakuia-bootctl sync || echo "vemakuia-bootctl: sync after $2 failed" >&2
    fi
    exit 0
fi
if ! getent passwd _vemakuia-dm >/dev/null 2>&1; then
    adduser --system --group --no-create-home --home /var/lib/vemakuia-dm --shell /usr/sbin/nologin _vemakuia-dm || true
fi
mkdir -p /var/lib/vemakuia-dm
chown _vemakuia-dm:_vemakuia-dm /var/lib/vemakuia-dm || true
if command -v systemctl >/dev/null 2>&1; then
    systemctl enable vemakuia-dm.service >/dev/null 2>&1 || true
    systemctl enable vemakuia-firewall.service >/dev/null 2>&1 || true
fi
exit 0
EOF
fix_deb_perms "$SHELL_STAGE"
dpkg-deb --root-owner-group --build "$SHELL_STAGE" "$DEBS_OUT/vemakuia-shell-rs_${VERSION}_${ARCH}.deb"

echo "==> Staging vemakuia-setup_${VERSION}_${ARCH}.deb..."
SETUP_STAGE="$STAGE/vemakuia-setup"
cp -a "$PKG_SRC/vemakuia-setup" "$SETUP_STAGE"
mkdir -p "$SETUP_STAGE/usr/libexec/vemakuia" "$SETUP_STAGE/usr/bin"
install -m 0755 "$BIN_DIR/vemakuia-setup" "$SETUP_STAGE/usr/libexec/vemakuia/vemakuia-setup"
ln -sf /usr/libexec/vemakuia/vemakuia-setup "$SETUP_STAGE/usr/bin/vemakuia-setup"
fix_deb_perms "$SETUP_STAGE"
dpkg-deb --root-owner-group --build "$SETUP_STAGE" "$DEBS_OUT/vemakuia-setup_${VERSION}_${ARCH}.deb"

for asset_pkg in vemakuia-backgrounds vemakuia-boot-splash vemakuia-cursors; do
    echo "==> Staging ${asset_pkg}_${VERSION}_all.deb..."
    ASTAGE="$STAGE/$asset_pkg"
    mkdir -p "$ASTAGE/DEBIAN"
    PYTHONPATH="$REPO_ROOT/packaging/pylib${PYTHONPATH:+:$PYTHONPATH}" \
        python3 "$ASSET_SRC/$asset_pkg/install.py" --system --destdir "$ASTAGE"
    for hook in preinst postinst prerm postrm; do
        src_hook="$ASSET_SRC/$asset_pkg/packaging/$hook"
        if [[ -f "$src_hook" ]]; then
            if head -n 1 "$src_hook" | grep -q '^#!'; then
                cp "$src_hook" "$ASTAGE/DEBIAN/$hook"
            else
                { printf '#!/bin/sh\nset -e\n'; cat "$src_hook"; } > "$ASTAGE/DEBIAN/$hook"
            fi
        fi
    done
    python3 - "$ASSET_SRC/$asset_pkg/packaging/package.toml" "$ASTAGE/DEBIAN/control" "$VERSION" <<'PY'
import sys, tomllib
toml_path, out_path, ver = sys.argv[1:4]
with open(toml_path, "rb") as f:
    pkg = tomllib.load(f)["package"]
desc_lines = [l.strip() or "." for l in pkg["description"].strip().splitlines()]
body = "\n ".join(desc_lines)
deps = ", ".join(pkg.get("depends", []))
lines = [
    f"Package: {pkg['name']}",
    f"Version: {ver}",
    f"Architecture: {pkg.get('architecture', 'all')}",
    "Maintainer: VemakuiaOS <vemakuiaos@localhost>",
    f"Section: {pkg.get('section', 'misc')}",
    "Priority: optional",
]
if deps:
    lines.append(f"Depends: {deps}")
lines.append(f"Description: {pkg['summary']}")
lines.append(f" {body}")
with open(out_path, "w") as out:
    out.write("\n".join(lines) + "\n")
PY
    fix_deb_perms "$ASTAGE"
    dpkg-deb --root-owner-group --build "$ASTAGE" "$DEBS_OUT/${asset_pkg}_${VERSION}_all.deb"
done

for static_pkg in vemakuia-release vemakuia-live vemakuia-os-desktop; do
    echo "==> Staging ${static_pkg}_${VERSION}_all.deb..."
    PSTAGE="$STAGE/$static_pkg"
    cp -a "$PKG_SRC/$static_pkg" "$PSTAGE"
    fix_deb_perms "$PSTAGE"
    dpkg-deb --root-owner-group --build "$PSTAGE" "$DEBS_OUT/${static_pkg}_${VERSION}_all.deb"
done

echo "==> Done! Packages written to $DEBS_OUT:"
ls -lh "$DEBS_OUT"
