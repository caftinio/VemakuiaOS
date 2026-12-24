//! Files `vemakuia-bootctl install` writes into an installed system (from `data/fastboot/target`).

/// `(path inside the root, contents, mode)`.
pub type Asset = (&'static str, &'static str, u32);

pub const LEAN_CONF: Asset = (
    "/etc/initramfs-tools/conf.d/90-vemakuia-lean.conf",
    include_str!("../../../data/fastboot/target/etc/initramfs-tools/conf.d/90-vemakuia-lean.conf"),
    0o644,
);
pub const LEAN_HOOK: Asset = (
    "/etc/initramfs-tools/hooks/zz-vemakuia-lean",
    include_str!("../../../data/fastboot/target/etc/initramfs-tools/hooks/zz-vemakuia-lean"),
    0o755,
);
pub const SPLASH_INIT_TOP: Asset = (
    "/etc/initramfs-tools/scripts/init-top/vemakuia-splash",
    include_str!("../../../data/fastboot/target/etc/initramfs-tools/scripts/init-top/vemakuia-splash"),
    0o755,
);
pub const PANIC_FALLBACK: Asset = (
    "/etc/initramfs-tools/scripts/panic/vemakuia-fallback",
    include_str!("../../../data/fastboot/target/etc/initramfs-tools/scripts/panic/vemakuia-fallback"),
    0o755,
);
pub const GRUB_SB_ROUTER: Asset = (
    "/etc/grub.d/01_vemakuia_sb_router",
    include_str!("../../../data/fastboot/target/etc/grub.d/01_vemakuia_sb_router"),
    0o755,
);
pub const GRUB_FULL_ENTRY: Asset = (
    "/etc/grub.d/11_vemakuia_full",
    include_str!("../../../data/fastboot/target/etc/grub.d/11_vemakuia_full"),
    0o755,
);
pub const CMDLINE_POLICY: Asset = (
    "/etc/vemakuia/boot/cmdline.d/50-vemakuia.conf",
    include_str!("../../../data/fastboot/target/etc/vemakuia/boot/cmdline.d/50-vemakuia.conf"),
    0o644,
);

/// Start-up image files every mode gets.
pub const INITRAMFS: [Asset; 4] = [LEAN_CONF, LEAN_HOOK, SPLASH_INIT_TOP, PANIC_FALLBACK];

/// Keyboard drivers an encrypted system needs in the start-up image for the passphrase.
pub const LUKS_KEYBOARD_MODULES: [&str; 8] = ["usbhid", "hid_generic", "xhci_pci", "xhci_hcd", "atkbd", "i8042", "hid_apple", "hid_logitech_dj"];
pub const LUKS_MODULES_BEGIN: &str = "# BEGIN vemakuia-bootctl: passphrase keyboard";
pub const LUKS_MODULES_END: &str = "# END vemakuia-bootctl";

/// `90-vemakuia-lean.conf` of a system set up with the broad start-up image (`--initrd full`).
pub const BROAD_CONF: &str = "# VemakuiaOS broad start-up image (written by vemakuia-bootctl install --initrd full).\n# All storage and input drivers, as before the lean image was set up.\nMODULES=most\nCOMPRESS=zstd\n";

/// Full-driver start-up image config (`MODULES=most`), used for the fallback UKI.
pub const FULL_CONF: &str = "# VemakuiaOS full-driver start-up image (vemakuia-bootctl fallback).\nMODULES=most\nCOMPRESS=zstd\nCOMPRESSLEVEL=19\nVEMAKUIA_INITRD_FULL=1\n";
