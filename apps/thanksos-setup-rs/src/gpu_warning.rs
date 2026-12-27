//! The live session's graphics warning (`thanksos-setup --check-nvidia-warning`): on the NVIDIA live
//! ISO, an NVIDIA display device that is not bound to the `nvidia` driver (Secure Boot blocking
//! the module, or a GPU the open kernel module does not support) gets a notice before installing.
//!
//! Pure decision logic over a sysfs tree, the live folder and the kernel command line, so the
//! tests point it at fake trees. The window itself is [`crate::ui::warning`].

use std::path::{Path, PathBuf};

/// PCI vendor id of NVIDIA.
pub const NVIDIA_VENDOR: &str = "0x10de";
/// PCI display classes that count: VGA compatible (0x0300) and 3D controller (0x0302).
pub const DISPLAY_CLASSES: [&str; 2] = ["0x0300", "0x0302"];
/// The kernel command line word that picks the open-source graphics drivers.
pub const FREEGPU_WORD: &str = "thanksos.freegpu";
/// Written by the ISO build (hook 77-nvidia-lists), non-empty only on the NVIDIA ISO.
pub const NVIDIA_LIST: &str = "remove-nvidia.list";

/// Where the check looks; [`Sources::from_env`] honours the same overrides the install steps
/// use (`THANKSOS_INSTALL_SYS`, `THANKSOS_INSTALL_LIVE`, `THANKSOS_INSTALL_CMDLINE`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sources {
    pub sys: PathBuf,
    pub live: PathBuf,
    pub cmdline: PathBuf,
}

impl Default for Sources {
    fn default() -> Self {
        Sources { sys: "/sys".into(), live: "/usr/share/thanksos-live".into(), cmdline: "/proc/cmdline".into() }
    }
}

impl Sources {
    pub fn from_env() -> Self {
        let d = Sources::default();
        let var = |k: &str, dflt: PathBuf| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or(dflt);
        Sources { sys: var("THANKSOS_INSTALL_SYS", d.sys), live: var("THANKSOS_INSTALL_LIVE", d.live), cmdline: var("THANKSOS_INSTALL_CMDLINE", d.cmdline) }
    }
}

/// An NVIDIA display device and the driver bound to it (`None` = no driver).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NvidiaDevice {
    pub addr: String,
    pub driver: Option<String>,
}

/// The notice: a title and a body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    pub title: String,
    pub body: String,
    pub devices: Vec<NvidiaDevice>,
}

/// Parse the NVIDIA removal package list (`remove-nvidia.list`) below `live`, returning `Some(pkgs)`
/// only when it exists and contains at least one valid package name (rejecting empty, whitespace-only,
/// and comment-only files). Shared by both the live warning and the installer's GPU driver step.
pub fn nvidia_removal_packages(live: &Path) -> Option<Vec<String>> {
    let text = std::fs::read_to_string(live.join(NVIDIA_LIST)).ok()?;
    let pkgs = crate::postinstall::parse_package_list(&text);
    (!pkgs.is_empty()).then_some(pkgs)
}

/// True only on the NVIDIA live ISO (`remove-nvidia.list` contains at least one package name).
pub fn is_nvidia_iso(live: &Path) -> bool {
    nvidia_removal_packages(live).is_some()
}

/// True when `thanksos.freegpu` is a word of the kernel command line text.
pub fn cmdline_has_freegpu(cmdline: &str) -> bool {
    cmdline.split_whitespace().any(|w| w == FREEGPU_WORD)
}

/// True when the user chose the open-source graphics drivers at boot.
pub fn is_freegpu(cmdline: &Path) -> bool {
    std::fs::read(cmdline).is_ok_and(|b| cmdline_has_freegpu(&String::from_utf8_lossy(&b)))
}

/// Does a PCI device with this vendor / class count as an NVIDIA display device?
pub fn is_nvidia_display(vendor: &str, class: &str) -> bool {
    let (v, c) = (vendor.trim().to_ascii_lowercase(), class.trim().to_ascii_lowercase());
    v == NVIDIA_VENDOR && DISPLAY_CLASSES.iter().any(|p| c.starts_with(p))
}

/// NVIDIA display devices under `sys/bus/pci/devices`, sorted by address, with their driver.
pub fn nvidia_devices(sys: &Path) -> Vec<NvidiaDevice> {
    let dir = sys.join("bus/pci/devices");
    let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut names: Vec<String> = rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    let mut out = Vec::new();
    for addr in names {
        let d = dir.join(&addr);
        let (Ok(vendor), Ok(class)) = (std::fs::read_to_string(d.join("vendor")), std::fs::read_to_string(d.join("class"))) else {
            continue;
        };
        if !is_nvidia_display(&vendor, &class) {
            continue;
        }
        let driver = std::fs::read_link(d.join("driver")).ok().and_then(|l| l.file_name().map(|n| n.to_string_lossy().into_owned()));
        out.push(NvidiaDevice { addr, driver });
    }
    out
}

/// The devices that need the notice: none unless this is the NVIDIA ISO without `thanksos.freegpu`;
/// then every NVIDIA display device whose driver is not `nvidia`.
pub fn unbound_nvidia(src: &Sources) -> Vec<NvidiaDevice> {
    if !is_nvidia_iso(&src.live) || is_freegpu(&src.cmdline) {
        return Vec::new();
    }
    nvidia_devices(&src.sys).into_iter().filter(|d| d.driver.as_deref() != Some("nvidia")).collect()
}

pub const TITLE: &str = "NVIDIA graphics driver is not active in this live session";

/// The notice for `devs` (`None` when the list is empty).
pub fn warning_for(devs: Vec<NvidiaDevice>) -> Option<Warning> {
    if devs.is_empty() {
        return None;
    }
    let listed = devs.iter().map(|d| format!("{} ({})", d.addr, d.driver.as_deref().unwrap_or("no driver"))).collect::<Vec<_>>().join(", ");
    let body = format!(
        "Detected NVIDIA graphics device(s) not bound to the nvidia driver: {listed}.\n\n\
         - UEFI Secure Boot: if Secure Boot is blocking the kernel module, enroll the MOK key \
         when prompted or disable Secure Boot in firmware settings.\n\
         - GTX 10-series (Pascal) and older GPUs: the open kernel module driver (595-open) \
         supports Turing (GTX 1650 / RTX 20-series) and newer only; open Device Manager after \
         installing to switch to a compatible closed-module driver branch."
    );
    Some(Warning { title: TITLE.into(), body, devices: devs })
}

/// The whole check: the notice to show, if any.
pub fn check(src: &Sources) -> Option<Warning> {
    warning_for(unbound_nvidia(src))
}

#[cfg(test)]
#[path = "../tests/unit/src/gpu_warning__tests.rs"]
mod tests;
