//! Native `zbus` `org.freedesktop.impl.portal.FileChooser` v4 backend + Unix socket IPC
//! + 30-minute idle auto-exit timer (1:1 contract with `thanksos-filedialog/portal.py`).

use std::collections::HashMap;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::future::Future;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::pin::Pin;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use thanksos_common_rs::cli;
use thanksos_common_rs::i18n;
use thanksos_common_rs::ipc::{InstanceLock, LineServer};
use thanksos_common_rs::shm_surface;
use thanksos_common_rs::text::TextEngine;
use thanksos_common_rs::theme::{self, ThemeMode, ThemeSnapshot};
use serde_json::json;
use zbus::zvariant::{Fd, ObjectPath, OwnedValue, Value};

use crate::fdcore::{
    self, bus_name, key_table, path_to_uri, sanitize_accept_label, sanitize_app_id, sanitize_name,
    sanitize_portal_title, DialogMode, DialogRequest, DialogResult, DialogSettings, FileFilter,
    PortalChoice, APP_NAME, OBJECT_PATH, PORTAL_VERSION,
};
use crate::fs_data::AssetIcons;
use crate::ui::{run_chooser_ui, run_chooser_ui_with_cache, RunOptions};
use crate::wake::{self, Wake};

// ---------------------------------------------------------------------------
// Zero-Dependency Oneshot Future for Concurrent Dialog Threads
// ---------------------------------------------------------------------------

struct OneshotState<T> {
    value: Option<T>,
    /// The sender is gone (sent or dropped): a pending receiver must resolve, never hang.
    closed: bool,
    waker: Option<Waker>,
}

/// Sending half. Dropping it without [`OneshotSender::send`] (a panicking or vanished UI
/// thread) still wakes the receiver with `None`, so a portal call can never wait forever.
struct OneshotSender<T>(Arc<Mutex<OneshotState<T>>>);

impl<T> OneshotSender<T> {
    fn send(self, val: T) {
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        guard.value = Some(val);
        // `Drop` marks the channel closed and wakes the receiver.
    }
}

impl<T> Drop for OneshotSender<T> {
    fn drop(&mut self) {
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        guard.closed = true;
        if let Some(w) = guard.waker.take() {
            w.wake();
        }
    }
}

struct OneshotReceiver<T>(Arc<Mutex<OneshotState<T>>>);

impl<T> Future for OneshotReceiver<T> {
    /// `None` when the sender was dropped without sending.
    type Output = Option<T>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(v) = guard.value.take() {
            Poll::Ready(Some(v))
        } else if guard.closed {
            Poll::Ready(None)
        } else {
            guard.waker = Some(cx.waker().clone());
            Poll::Pending
        }
    }
}

fn oneshot<T>() -> (OneshotSender<T>, OneshotReceiver<T>) {
    let st = Arc::new(Mutex::new(OneshotState {
        value: None,
        closed: false,
        waker: None,
    }));
    (OneshotSender(st.clone()), OneshotReceiver(st))
}

/// Answer used when the UI could not run or died: "other error" (the caller app un-blocks).
fn failed_result() -> DialogResult {
    DialogResult {
        code: 2,
        paths: Vec::new(),
        filter_index: None,
        choices: Vec::new(),
    }
}

/// Run one dialog UI, turning a panic into a failed (code 2) answer instead of a lost reply.
fn run_ui_catching(f: impl FnOnce() -> DialogResult) -> (DialogResult, bool) {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(r) => (r, false),
        Err(_) => {
            eprintln!("{APP_NAME}: dialog UI panicked; answering the portal call as failed");
            (failed_result(), true)
        }
    }
}

/// Clears `worker_busy` when the warm worker finishes a job, however the job ends.
struct BusyGuard<'a>(&'a AtomicBool);

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

// ---------------------------------------------------------------------------
// Shared Daemon State
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct ActiveDialogInfo {
    mode: String,
    title: String,
    app_id: String,
    cancel: Arc<AtomicBool>,
    wake: Wake,
}

struct UiJob {
    req: DialogRequest,
    opts: RunOptions,
    t0: Instant,
    reply: OneshotSender<DialogResult>,
}

struct DaemonShared {
    active_count: AtomicUsize,
    active_dialogs: Mutex<HashMap<String, ActiveDialogInfo>>,
    last_activity: Mutex<Instant>,
    stop: Arc<AtomicBool>,
    settings: DialogSettings,
    mock_uri: Option<PathBuf>,
    bus: String,
    worker_busy: AtomicBool,
    worker_tx: Mutex<Option<std::sync::mpsc::Sender<UiJob>>>,
}

impl DaemonShared {
    fn touch(&self) {
        if let Ok(mut g) = self.last_activity.lock() {
            *g = Instant::now();
        }
    }

    fn cancel_all(&self) {
        if let Ok(g) = self.active_dialogs.lock() {
            for d in g.values() {
                d.cancel.store(true, Ordering::SeqCst);
                d.wake.notify();
            }
        }
    }

    fn idle_timeout(&self) -> Option<Duration> {
        if let Ok(v) = env::var("THANKSOS_FILEDIALOG_IDLE_SECS") {
            if let Ok(secs) = v.trim().parse::<u64>() {
                return if secs == 0 {
                    None
                } else {
                    Some(Duration::from_secs(secs))
                };
            }
        }
        let mins = self.settings.idle_minutes();
        if mins == 0 {
            None
        } else {
            Some(Duration::from_secs(mins.saturating_mul(60)))
        }
    }

    fn idle_remaining_secs(&self) -> Option<u64> {
        if self.active_count.load(Ordering::SeqCst) > 0 {
            return None;
        }
        let limit = self.idle_timeout()?;
        let elapsed = self
            .last_activity
            .lock()
            .map(|t| t.elapsed())
            .unwrap_or_default();
        Some(limit.saturating_sub(elapsed).as_secs())
    }
}

pub const MAX_ACTIVE_DIALOGS: usize = 8;

/// Registers one running portal request for `--status` / idle-exit and unregisters it on drop
/// (also when the request future is dropped or the UI fails), so the daemon never believes a
/// dialog is still open.
struct ActiveDialogGuard<'a> {
    shared: &'a DaemonShared,
    handle: String,
}

impl<'a> ActiveDialogGuard<'a> {
    fn try_acquire(
        shared: &'a DaemonShared,
        handle: String,
        info: ActiveDialogInfo,
    ) -> Option<Self> {
        let mut cur = shared.active_count.load(Ordering::SeqCst);
        loop {
            if cur >= MAX_ACTIVE_DIALOGS {
                return None;
            }
            match shared.active_count.compare_exchange_weak(
                cur,
                cur + 1,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => break,
                Err(actual) => cur = actual,
            }
        }
        if let Ok(mut g) = shared.active_dialogs.lock() {
            g.insert(handle.clone(), info);
        }
        Some(Self { shared, handle })
    }
}

impl Drop for ActiveDialogGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut g) = self.shared.active_dialogs.lock() {
            g.remove(&self.handle);
        }
        self.shared.active_count.fetch_sub(1, Ordering::SeqCst);
        self.shared.touch();
    }
}

impl DaemonShared {
    /// Hand a dialog to the warm worker when it is idle, else to a fresh thread. Never fails
    /// silently: a dead warm worker falls back to a thread instead of cancelling the call.
    fn dispatch_ui(&self, req: DialogRequest, opts: RunOptions, t0: Instant) -> OneshotReceiver<DialogResult> {
        self.dispatch_ui_with(req, opts, t0, run_chooser_ui)
    }

    /// [`Self::dispatch_ui`] with the thread-fallback UI runner injectable (tests use a stub).
    fn dispatch_ui_with(
        &self,
        req: DialogRequest,
        opts: RunOptions,
        t0: Instant,
        fallback: fn(DialogRequest, RunOptions) -> DialogResult,
    ) -> OneshotReceiver<DialogResult> {
        let (tx, rx) = oneshot();
        let mut job = Some(UiJob {
            req,
            opts,
            t0,
            reply: tx,
        });
        if self
            .worker_busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            let ch = self.worker_tx.lock().ok().and_then(|g| g.as_ref().cloned());
            if let Some(ch) = ch {
                match ch.send(job.take().expect("job present")) {
                    Ok(()) => return rx,
                    Err(std::sync::mpsc::SendError(back)) => job = Some(back),
                }
            }
            // Warm worker gone: forget it and run this dialog on its own thread.
            if let Ok(mut g) = self.worker_tx.lock() {
                *g = None;
            }
            self.worker_busy.store(false, Ordering::SeqCst);
        }
        let job = job.expect("job present");
        let spawned = std::thread::Builder::new()
            .name("fd-dialog".into())
            .spawn(move || {
                let UiJob { req, opts, reply, .. } = job;
                let (r, _) = run_ui_catching(|| fallback(req, opts));
                reply.send(r);
            });
        if spawned.is_err() {
            eprintln!("{APP_NAME}: cannot start a dialog thread");
        }
        // A failed spawn dropped the job (and its sender): the receiver resolves to `None`.
        rx
    }
}

// ---------------------------------------------------------------------------
// D-Bus Interfaces: Request & FileChooser
// ---------------------------------------------------------------------------

struct PortalRequest {
    creator_sender: Option<String>,
    cancel: Arc<AtomicBool>,
    wake: Wake,
}

fn authorize_request_close_sender(
    caller: Option<&str>,
    creator_sender: Option<&str>,
    portal_owner: Option<&str>,
) -> zbus::fdo::Result<()> {
    let Some(caller) = caller.filter(|s| !s.is_empty()) else {
        return Err(zbus::fdo::Error::AccessDenied(
            "Missing D-Bus sender for Request.Close".into(),
        ));
    };
    if creator_sender.is_some_and(|c| !c.is_empty() && c == caller) {
        return Ok(());
    }
    if portal_owner.is_some_and(|o| !o.is_empty() && o == caller) {
        return Ok(());
    }
    Err(zbus::fdo::Error::AccessDenied(
        "Only request creator or org.freedesktop.portal.Desktop may close request".into(),
    ))
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Request")]
impl PortalRequest {
    async fn close(
        &self,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(header)] hdr: zbus::message::Header<'_>,
    ) -> zbus::fdo::Result<()> {
        let caller = hdr.sender().map(|s| s.as_str());
        let portal_owner = if self
            .creator_sender
            .as_deref()
            .is_some_and(|c| !c.is_empty() && Some(c) == caller)
        {
            None
        } else {
            query_portal_frontend_owner(conn).await
        };
        authorize_request_close_sender(
            caller,
            self.creator_sender.as_deref(),
            portal_owner.as_deref(),
        )?;
        self.cancel.store(true, Ordering::SeqCst);
        self.wake.notify();
        Ok(())
    }
}

struct PortalFileChooser {
    shared: Arc<DaemonShared>,
}

const PORTAL_FRONTEND_BUS: &str = "org.freedesktop.portal.Desktop";

fn direct_call_bypass_allowed(
    is_test_build: bool,
    allow_direct_env: bool,
    has_private_bus_scope: bool,
) -> bool {
    is_test_build || (allow_direct_env && has_private_bus_scope)
}

fn portal_direct_bypass_enabled() -> bool {
    direct_call_bypass_allowed(
        cfg!(test),
        env::var("THANKSOS_FILEDIALOG_ALLOW_DIRECT").as_deref() == Ok("1"),
        fdcore::bus_scope().is_some(),
    )
}

async fn query_portal_frontend_owner(conn: &zbus::Connection) -> Option<String> {
    let owner: String = conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetNameOwner",
            &(PORTAL_FRONTEND_BUS,),
        )
        .await
        .ok()
        .and_then(|m| m.body().deserialize().ok())
        .unwrap_or_default();
    if owner.is_empty() {
        None
    } else {
        Some(owner)
    }
}

async fn verify_portal_sender(
    conn: &zbus::Connection,
    hdr: &zbus::message::Header<'_>,
) -> zbus::fdo::Result<()> {
    if portal_direct_bypass_enabled() {
        return Ok(());
    }
    let Some(sender) = hdr.sender().map(|s| s.as_str().to_string()) else {
        return Err(zbus::fdo::Error::AccessDenied(
            "Missing D-Bus sender for portal backend".into(),
        ));
    };
    let owner = query_portal_frontend_owner(conn).await.unwrap_or_default();
    if owner.is_empty() || sender != owner {
        return Err(zbus::fdo::Error::AccessDenied(
            "Only org.freedesktop.portal.Desktop may invoke portal backend".into(),
        ));
    }
    Ok(())
}

// Portal methods take the arguments the D-Bus interface defines.
#[allow(clippy::too_many_arguments)]
impl PortalFileChooser {
    async fn run_request(
        &self,
        conn: &zbus::Connection,
        hdr: &zbus::message::Header<'_>,
        server: &zbus::ObjectServer,
        kind: &str,
        handle: ObjectPath<'_>,
        meta: (&str, &str, &str),
        options: HashMap<String, Value<'_>>,
    ) -> zbus::fdo::Result<(u32, HashMap<String, OwnedValue>)> {
        verify_portal_sender(conn, hdr).await?;
        let creator_sender = hdr.sender().map(|s| s.as_str().to_string());
        // Reload active locale on every portal request so language changes take effect immediately
        // in the warm 30-minute resident daemon without requiring a restart.
        let _ = i18n::reload_active_locale();
        let (app_id, parent_window, title) = meta;
        let req = decode_portal_request(kind, title, app_id, parent_window, &options);
        let handle_str = handle.as_str().to_string();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let cancel_wake = Wake::new();

        let Some(active) = ActiveDialogGuard::try_acquire(
            &self.shared,
            handle_str,
            ActiveDialogInfo {
                mode: req.mode.as_str().to_string(),
                title: req.title.clone(),
                app_id: req.app_id.clone(),
                cancel: cancel_flag.clone(),
                wake: cancel_wake.clone(),
            },
        ) else {
            return Err(zbus::fdo::Error::LimitsExceeded(
                "Too many concurrent file dialogs".into(),
            ));
        };

        let _ = server
            .at(
                handle.clone(),
                PortalRequest {
                    creator_sender,
                    cancel: cancel_flag.clone(),
                    wake: cancel_wake.clone(),
                },
            )
            .await;

        let res = if let Some(ref mock_p) = self.shared.mock_uri {
            DialogResult {
                code: 0,
                paths: vec![mock_p.clone()],
                filter_index: if req.filters.is_empty() {
                    None
                } else {
                    Some(req.filter_index)
                },
                choices: req
                    .choices
                    .iter()
                    .map(|c| (c.id.clone(), c.value.clone()))
                    .collect(),
            }
        } else {
            let run_opts = RunOptions {
                theme_override: None,
                shot: None,
                test_sock: None,
                cancel_flag: Some(cancel_flag.clone()),
                stop_flag: Some(self.shared.stop.clone()),
                cancel_wake: Some(cancel_wake.clone()),
            };
            self.shared
                .dispatch_ui(req.clone(), run_opts, Instant::now())
                .await
                .unwrap_or_else(failed_result)
        };

        let _ = server.remove::<PortalRequest, _>(handle).await;
        drop(active);

        if res.code == 0 {
            Ok((0u32, encode_portal_results(&req, &res)))
        } else {
            Ok((res.code, HashMap::new()))
        }
    }
}

#[allow(clippy::too_many_arguments)]
#[zbus::interface(name = "org.freedesktop.impl.portal.FileChooser")]
impl PortalFileChooser {
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        PORTAL_VERSION
    }

    async fn open_file(
        &self,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(header)] hdr: zbus::message::Header<'_>,
        #[zbus(object_server)] server: &zbus::ObjectServer,
        handle: ObjectPath<'_>,
        app_id: &str,
        parent_window: &str,
        title: &str,
        options: HashMap<String, Value<'_>>,
    ) -> zbus::fdo::Result<(u32, HashMap<String, OwnedValue>)> {
        self.run_request(
            conn,
            &hdr,
            server,
            "open",
            handle,
            (app_id, parent_window, title),
            options,
        )
        .await
    }

    async fn save_file(
        &self,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(header)] hdr: zbus::message::Header<'_>,
        #[zbus(object_server)] server: &zbus::ObjectServer,
        handle: ObjectPath<'_>,
        app_id: &str,
        parent_window: &str,
        title: &str,
        options: HashMap<String, Value<'_>>,
    ) -> zbus::fdo::Result<(u32, HashMap<String, OwnedValue>)> {
        self.run_request(
            conn,
            &hdr,
            server,
            "save",
            handle,
            (app_id, parent_window, title),
            options,
        )
        .await
    }

    async fn save_files(
        &self,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(header)] hdr: zbus::message::Header<'_>,
        #[zbus(object_server)] server: &zbus::ObjectServer,
        handle: ObjectPath<'_>,
        app_id: &str,
        parent_window: &str,
        title: &str,
        options: HashMap<String, Value<'_>>,
    ) -> zbus::fdo::Result<(u32, HashMap<String, OwnedValue>)> {
        self.run_request(
            conn,
            &hdr,
            server,
            "savefiles",
            handle,
            (app_id, parent_window, title),
            options,
        )
        .await
    }
}

// ---------------------------------------------------------------------------
// D-Bus Interface: org.freedesktop.impl.portal.Settings (v2)
// ---------------------------------------------------------------------------

pub const SETTINGS_PORTAL_VERSION: u32 = 2;
pub const OPEN_URI_PORTAL_VERSION: u32 = 4;
pub const NS_APPEARANCE: &str = "org.freedesktop.appearance";
pub const NS_GNOME_INTERFACE: &str = "org.gnome.desktop.interface";
pub const MAX_OPEN_URI_LEN: usize = 4096;
pub const MAX_SETTINGS_NAMESPACES: usize = 64;
pub const MAX_SETTINGS_PATTERN_LEN: usize = 256;

const FORBIDDEN_FS_PREFIXES: &[&str] = &["/proc", "/sys", "/dev"];

const DANGEROUS_LAUNCH_ENV: &[&str] = &[
    "LD_PRELOAD",
    "LD_LIBRARY_PATH",
    "LD_AUDIT",
    "LD_DEBUG",
    "LD_ORIGIN_PATH",
    "PYTHONPATH",
    "PYTHONSTARTUP",
    "PYTHONHOME",
    "PERL5LIB",
    "PERL5OPT",
    "RUBYOPT",
    "NODE_OPTIONS",
    "BASH_ENV",
    "ENV",
    "IFS",
    "CDPATH",
    "GCONV_PATH",
    "HOSTALIASES",
    "LOCALDOMAIN",
    "RES_OPTIONS",
    "GTK_MODULES",
    "QT_PLUGIN_PATH",
];

/// Convert a `#rrggbb` accent hex colour to normalized `(r, g, b)` floats in `0.0..=1.0`.
pub fn accent_hex_to_rgb_f64(hex: &str) -> (f64, f64, f64) {
    let (r, g, b) = theme::hex_to_rgb(hex)
        .or_else(|| theme::hex_to_rgb(theme::DEFAULT_ACCENT))
        .unwrap_or((0x00, 0x00, 0x00));
    (
        f64::from(r) / 255.0,
        f64::from(g) / 255.0,
        f64::from(b) / 255.0,
    )
}

/// Spec-compliant XDG Portal Settings namespace matcher:
/// matches exact names, catch-all `""` or `"*"`, or a trailing `.*` namespace prefix glob
/// (e.g. `"org.gnome.*"` matches `"org.gnome.desktop.interface"` but never arbitrary substrings).
pub fn namespace_matches_glob(pattern: &str, namespace: &str) -> bool {
    if pattern.len() > MAX_SETTINGS_PATTERN_LEN {
        return false;
    }
    if pattern.is_empty() || pattern == "*" {
        return true;
    }
    if let Some(prefix) = pattern.strip_suffix(".*") {
        if prefix.is_empty() || prefix.contains('*') {
            return false;
        }
        return namespace
            .strip_prefix(prefix)
            .and_then(|rest| rest.strip_prefix('.'))
            .is_some_and(|sub| !sub.is_empty());
    }
    if pattern.contains('*') {
        return false;
    }
    pattern == namespace
}

/// Validate `ReadAll` namespace filter bounds against DoS inputs.
pub fn validate_settings_namespaces(namespaces: &[String]) -> Result<(), String> {
    if namespaces.len() > MAX_SETTINGS_NAMESPACES {
        return Err(format!(
            "Too many settings namespace filters (max {MAX_SETTINGS_NAMESPACES})"
        ));
    }
    for pat in namespaces {
        if pat.len() > MAX_SETTINGS_PATTERN_LEN {
            return Err(format!(
                "Settings namespace pattern exceeds {MAX_SETTINGS_PATTERN_LEN} bytes"
            ));
        }
    }
    Ok(())
}

/// Validate `Read` / `ReadOne` `(namespace, key)` bounds.
pub fn validate_settings_key(namespace: &str, key: &str) -> Result<(), String> {
    if namespace.len() > MAX_SETTINGS_PATTERN_LEN || key.len() > MAX_SETTINGS_PATTERN_LEN {
        return Err(format!(
            "Settings namespace or key exceeds {MAX_SETTINGS_PATTERN_LEN} bytes"
        ));
    }
    Ok(())
}

/// Build the full `org.freedesktop.impl.portal.Settings` map from an THANKSOS [`ThemeSnapshot`].
pub fn build_portal_settings_snapshot(
    snap: &ThemeSnapshot,
) -> HashMap<String, HashMap<String, OwnedValue>> {
    let is_light = snap.apps_mode == ThemeMode::Light;
    let color_scheme_u32: u32 = if is_light { 2 } else { 1 };
    let color_scheme_str: &str = if is_light {
        "prefer-light"
    } else {
        "prefer-dark"
    };
    let accent_rgb = accent_hex_to_rgb_f64(&snap.accent);

    let mut appearance: HashMap<String, OwnedValue> = HashMap::new();
    appearance.insert("color-scheme".to_string(), OwnedValue::from(color_scheme_u32));
    if let Ok(v) = OwnedValue::try_from(Value::from(accent_rgb)) {
        appearance.insert("accent-color".to_string(), v);
    }
    appearance.insert("contrast".to_string(), OwnedValue::from(0u32));

    let mut gnome_iface: HashMap<String, OwnedValue> = HashMap::new();
    if let Ok(v) = OwnedValue::try_from(Value::from(color_scheme_str)) {
        gnome_iface.insert("color-scheme".to_string(), v);
    }
    if let Ok(v) = OwnedValue::try_from(Value::from("Arial 10")) {
        gnome_iface.insert("font-name".to_string(), v);
    }
    if let Ok(v) = OwnedValue::try_from(Value::from("thanksos")) {
        gnome_iface.insert("cursor-theme".to_string(), v);
    }

    let mut out = HashMap::new();
    out.insert(NS_APPEARANCE.to_string(), appearance);
    out.insert(NS_GNOME_INTERFACE.to_string(), gnome_iface);
    out
}

/// Pure `ReadAll` implementation over a given [`ThemeSnapshot`].
pub fn settings_read_all_from(
    snap: &ThemeSnapshot,
    namespaces: &[String],
) -> HashMap<String, HashMap<String, OwnedValue>> {
    let all = build_portal_settings_snapshot(snap);
    let bounded = &namespaces[..namespaces.len().min(MAX_SETTINGS_NAMESPACES)];
    if bounded.is_empty() || bounded.iter().any(|p| p.is_empty()) {
        return all;
    }
    all.into_iter()
        .filter(|(ns, _)| bounded.iter().any(|pat| namespace_matches_glob(pat, ns)))
        .collect()
}

/// Pure `Read` / `ReadOne` implementation over a given [`ThemeSnapshot`].
pub fn settings_read_one_from(
    snap: &ThemeSnapshot,
    namespace: &str,
    key: &str,
) -> zbus::fdo::Result<OwnedValue> {
    let mut all = build_portal_settings_snapshot(snap);
    all.get_mut(namespace)
        .and_then(|ns_map| ns_map.remove(key))
        .ok_or_else(|| zbus::fdo::Error::Failed(format!("Setting not found: {namespace}.{key}")))
}

struct PortalSettings {
    shared: Arc<DaemonShared>,
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Settings")]
impl PortalSettings {
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        SETTINGS_PORTAL_VERSION
    }

    #[zbus(name = "ReadAll")]
    async fn read_all(
        &self,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(header)] hdr: zbus::message::Header<'_>,
        namespaces: Vec<String>,
    ) -> zbus::fdo::Result<HashMap<String, HashMap<String, OwnedValue>>> {
        verify_portal_sender(conn, &hdr).await?;
        validate_settings_namespaces(&namespaces).map_err(zbus::fdo::Error::InvalidArgs)?;
        self.shared.touch();
        let snap = theme::current_theme();
        Ok(settings_read_all_from(&snap, &namespaces))
    }

    #[zbus(name = "Read")]
    async fn read(
        &self,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(header)] hdr: zbus::message::Header<'_>,
        namespace: String,
        key: String,
    ) -> zbus::fdo::Result<OwnedValue> {
        verify_portal_sender(conn, &hdr).await?;
        validate_settings_key(&namespace, &key).map_err(zbus::fdo::Error::InvalidArgs)?;
        self.shared.touch();
        let snap = theme::current_theme();
        settings_read_one_from(&snap, &namespace, &key)
    }

    #[zbus(name = "ReadOne")]
    async fn read_one(
        &self,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(header)] hdr: zbus::message::Header<'_>,
        namespace: String,
        key: String,
    ) -> zbus::fdo::Result<OwnedValue> {
        verify_portal_sender(conn, &hdr).await?;
        validate_settings_key(&namespace, &key).map_err(zbus::fdo::Error::InvalidArgs)?;
        self.shared.touch();
        let snap = theme::current_theme();
        settings_read_one_from(&snap, &namespace, &key)
    }

    #[zbus(signal, name = "SettingChanged")]
    async fn setting_changed(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        namespace: &str,
        key: &str,
        value: Value<'_>,
    ) -> zbus::Result<()>;
}

// ---------------------------------------------------------------------------
// D-Bus Interface: org.freedesktop.impl.portal.OpenURI (v4)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidatedOpenTarget {
    ExternalUri(String),
    LocalPath(PathBuf),
}

/// Returns true if `path` is under `/proc`, `/sys`, or `/dev`.
pub fn is_forbidden_system_path(path: &Path) -> bool {
    FORBIDDEN_FS_PREFIXES
        .iter()
        .any(|prefix| path == Path::new(prefix) || path.starts_with(prefix))
}

fn validate_raw_path_bytes(raw: &[u8]) -> Result<(), String> {
    if raw.is_empty() {
        return Err("Empty path".into());
    }
    if raw.len() > MAX_OPEN_URI_LEN {
        return Err("Path exceeds maximum allowed length".into());
    }
    if raw.iter().any(|&b| b == 0 || b < 0x20 || b == 0x7f) {
        return Err("Path contains forbidden control or NUL characters".into());
    }
    if raw.starts_with(b"-") {
        return Err("Path must not start with '-'".into());
    }
    if raw.ends_with(b" (deleted)") {
        return Err("Path refers to a deleted file".into());
    }
    if let Ok(s) = std::str::from_utf8(raw) {
        if s.chars().any(char::is_control) {
            return Err("Path contains forbidden Unicode control characters".into());
        }
    }
    Ok(())
}

/// Validate a filesystem path for `OpenURI` / `OpenFile` / `OpenDirectory`.
/// Always returns the canonicalized path and fails closed if canonicalization or stat fails,
/// or if the target is not a regular file or directory.
pub fn validate_open_path(path: &Path) -> Result<PathBuf, String> {
    validate_raw_path_bytes(path.as_os_str().as_bytes())?;
    if !path.is_absolute() {
        return Err("Path must be absolute".into());
    }
    for comp in path.components() {
        if matches!(comp, Component::ParentDir) {
            return Err("Path traversal ('..') is forbidden".into());
        }
    }
    if is_forbidden_system_path(path) {
        return Err("Access to /proc, /sys, and /dev is forbidden".into());
    }
    let canon = fs::canonicalize(path)
        .map_err(|e| format!("Cannot canonicalize path: {e}"))?;
    validate_raw_path_bytes(canon.as_os_str().as_bytes())?;
    if !canon.is_absolute() {
        return Err("Resolved path must be absolute".into());
    }
    if is_forbidden_system_path(&canon) {
        return Err("Resolved path points into forbidden system tree".into());
    }
    let meta = fs::metadata(&canon)
        .map_err(|e| format!("Cannot inspect resolved path metadata: {e}"))?;
    let ft = meta.file_type();
    if !ft.is_file() && !ft.is_dir() {
        return Err("Path must refer to a regular file or directory".into());
    }
    Ok(canon)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Percent-decode an ASCII slice into raw bytes, rejecting malformed `%` escapes and any
/// decoded control/NUL byte (`< 0x20` or `0x7f`).
fn percent_decode_strict_no_ctl(s: &str) -> Result<Vec<u8>, String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err("Truncated percent-escape in URI".into());
            }
            let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2])) else {
                return Err("Malformed percent-escape in URI".into());
            };
            let decoded = (hi << 4) | lo;
            if decoded < 0x20 || decoded == 0x7f {
                return Err("URI contains percent-encoded control or newline character".into());
            }
            out.push(decoded);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Ok(out)
}

const DANGEROUS_MAILTO_PARAMS: &[&str] = &[
    "attach",
    "attachment",
    "attachments",
    "x-attach",
    "x-attachment",
    "file",
    "filename",
    "body-file",
    "include",
    "content-type",
    "mime-version",
    "from",
    "sender",
    "return-path",
];

fn validate_mailto_rest(rest: &str) -> Result<(), String> {
    if rest.is_empty() || rest.starts_with('-') || rest.chars().any(char::is_whitespace) {
        return Err("Invalid mailto URI".into());
    }
    // Reject percent-encoded NUL/CR/LF/control chars anywhere in mailto URI (prevents header injection).
    let _ = percent_decode_strict_no_ctl(rest)?;
    let (addr_part, query_opt) = match rest.split_once('?') {
        Some((a, q)) => (a, Some(q)),
        None => (rest, None),
    };
    if addr_part.starts_with('-') {
        return Err("Invalid mailto recipient".into());
    }
    if let Some(query) = query_opt {
        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let raw_key = pair.split_once('=').map(|(k, _)| k).unwrap_or(pair);
            let decoded_key = percent_decode_strict_no_ctl(raw_key)?;
            let key_str = std::str::from_utf8(&decoded_key)
                .map_err(|_| "Non-UTF-8 mailto query parameter".to_string())?;
            if key_str.is_empty()
                || !key_str.as_bytes()[0].is_ascii_alphabetic()
                || !key_str
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            {
                return Err("Invalid mailto query parameter name".into());
            }
            let lower = key_str.to_ascii_lowercase();
            if DANGEROUS_MAILTO_PARAMS.contains(&lower.as_str())
                || lower.starts_with("attach")
                || lower.starts_with("x-attach")
            {
                return Err(format!("Blocked dangerous mailto parameter: {lower}"));
            }
        }
    }
    Ok(())
}

fn validate_http_authority(authority: &str) -> Result<(), String> {
    if authority.is_empty() || authority.starts_with('-') {
        return Err("HTTP(S) URI missing valid host".into());
    }
    if authority.contains('@') {
        return Err("HTTP(S) URI must not contain userinfo ('@')".into());
    }
    if authority.contains('\\') {
        return Err("HTTP(S) URI authority must not contain backslashes".into());
    }
    let host = if let Some(after_bracket) = authority.strip_prefix('[') {
        let Some((ipv6, tail)) = after_bracket.split_once(']') else {
            return Err("HTTP(S) URI has unclosed IPv6 bracket".into());
        };
        if ipv6.is_empty()
            || !ipv6
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || matches!(b, b':' | b'.'))
        {
            return Err("HTTP(S) URI has invalid IPv6 host".into());
        }
        if !tail.is_empty() {
            let Some(port) = tail.strip_prefix(':') else {
                return Err("HTTP(S) URI has invalid trailing characters after IPv6 host".into());
            };
            if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
                return Err("HTTP(S) URI has invalid port".into());
            }
        }
        ipv6
    } else {
        if authority.contains('[') || authority.contains(']') {
            return Err("HTTP(S) URI has malformed host brackets".into());
        }
        if let Some((h, port)) = authority.rsplit_once(':') {
            if h.is_empty() {
                return Err("HTTP(S) URI missing host before port".into());
            }
            if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
                return Err("HTTP(S) URI has invalid port".into());
            }
            h
        } else {
            authority
        }
    };
    if host.is_empty()
        || host.starts_with('-')
        || host.starts_with('.')
        || host.ends_with('.')
        || host.contains("..")
    {
        return Err("HTTP(S) URI has malformed host".into());
    }
    Ok(())
}

/// Strict allowlist URI validation for `org.freedesktop.impl.portal.OpenURI.OpenURI`.
/// Allows ONLY `http`, `https`, `mailto`, and `file`. Rejects dangerous schemes,
/// control characters, NUL bytes, leading `-` flag injection, and > 4096-byte URIs.
pub fn validate_open_uri(uri: &str) -> Result<ValidatedOpenTarget, String> {
    if uri.is_empty() {
        return Err("Empty URI".into());
    }
    if uri.len() > MAX_OPEN_URI_LEN {
        return Err(format!("URI exceeds {MAX_OPEN_URI_LEN} byte limit"));
    }
    if uri
        .bytes()
        .any(|b| b == 0 || b < 0x20 || b == 0x7f)
        || uri.chars().any(char::is_control)
    {
        return Err("URI contains forbidden control or NUL characters".into());
    }
    if uri.trim() != uri {
        return Err("URI must not have leading or trailing whitespace".into());
    }
    if uri.starts_with('-') {
        return Err("URI must not start with '-' (flag injection)".into());
    }
    let Some((raw_scheme, rest)) = uri.split_once(':') else {
        return Err("URI missing scheme".into());
    };
    if raw_scheme.is_empty()
        || !raw_scheme.as_bytes()[0].is_ascii_alphabetic()
        || !raw_scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    {
        return Err("Invalid URI scheme syntax".into());
    }
    let scheme = raw_scheme.to_ascii_lowercase();
    match scheme.as_str() {
        "http" | "https" => {
            if uri.chars().any(char::is_whitespace) {
                return Err("HTTP(S) URI must not contain whitespace".into());
            }
            let Some(after_slashes) = rest.strip_prefix("//") else {
                return Err("HTTP(S) URI must contain '://'".into());
            };
            let authority = after_slashes
                .split(['/', '?', '#'])
                .next()
                .unwrap_or("");
            validate_http_authority(authority)?;
            Ok(ValidatedOpenTarget::ExternalUri(uri.to_string()))
        }
        "mailto" => {
            validate_mailto_rest(rest)?;
            Ok(ValidatedOpenTarget::ExternalUri(uri.to_string()))
        }
        "file" => Err(
            "Local files must be opened via OpenFile with a file descriptor, not OpenURI".into(),
        ),
        _ => Err(format!("Blocked URI scheme: {scheme}")),
    }
}

/// Verified metadata resolved directly from an open portal file descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedFdTarget {
    pub path: PathBuf,
    pub dev: u64,
    pub ino: u64,
    pub mode: u32,
    pub is_dir: bool,
    pub executable_magic: bool,
}

const DANGEROUS_OPEN_EXTS: &[&str] = &[
    "desktop", "sh", "bash", "zsh", "ksh", "csh", "dash", "fish", "appimage", "run", "bin",
    "elf", "exe", "bat", "cmd", "com", "msi", "jar", "py", "pl", "rb", "awk", "command",
];

/// Returns `true` if opening `path` could directly execute code (execute bit set, ELF/shebang
/// magic bytes read from the verified FD, or an executable/launcher extension such as `.desktop`,
/// `.sh`, `.AppImage`).
pub fn is_dangerous_executable_target(path: &Path, mode: u32, executable_magic: bool) -> bool {
    if (mode & libc::S_IFMT) == libc::S_IFDIR {
        return false;
    }
    if executable_magic || (mode & 0o111) != 0 {
        return true;
    }
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            let low = ext.to_ascii_lowercase();
            DANGEROUS_OPEN_EXTS.contains(&low.as_str())
        })
}

fn fd_has_executable_magic(raw_fd: RawFd) -> bool {
    let mut head = [0u8; 4];
    // SAFETY: `pread(2)` reads up to 4 bytes at offset 0 without mutating the file offset.
    let n = unsafe { libc::pread(raw_fd, head.as_mut_ptr().cast(), head.len(), 0) };
    if n >= 4 && head == [0x7f, b'E', b'L', b'F'] {
        return true;
    }
    if n >= 2 && head[0] == b'#' && head[1] == b'!' {
        return true;
    }
    false
}

/// Safely resolve a portal Unix FD via `fstat` + `/proc/self/fd/<fd>`, returning verified identity
/// metadata and executable magic detection directly from the open descriptor.
pub fn resolve_safe_fd_target(raw_fd: RawFd, for_directory: bool) -> Result<ResolvedFdTarget, String> {
    if raw_fd < 0 {
        return Err("Invalid negative file descriptor".into());
    }
    let mut fd_stat: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `fd_stat` is valid writable storage for `fstat(2)`.
    if unsafe { libc::fstat(raw_fd, &mut fd_stat) } != 0 {
        return Err("fstat failed on portal file descriptor".into());
    }
    let ftype = fd_stat.st_mode & libc::S_IFMT;
    let is_reg = ftype == libc::S_IFREG;
    let is_dir = ftype == libc::S_IFDIR;
    if !is_reg && !is_dir {
        return Err("File descriptor must refer to a regular file or directory".into());
    }
    if fd_stat.st_nlink == 0 {
        return Err("File descriptor refers to an unlinked/deleted file".into());
    }

    let proc_link = PathBuf::from(format!("/proc/self/fd/{raw_fd}"));
    let resolved = fs::read_link(&proc_link)
        .map_err(|e| format!("Cannot resolve /proc/self/fd/{raw_fd}: {e}"))?;
    let canon = validate_open_path(&resolved)?;

    // Verify the canonicalized path on disk matches the exact (dev, ino) and file type of the open fd.
    let disk_meta = fs::metadata(&canon)
        .map_err(|e| format!("Resolved fd target does not exist on filesystem: {e}"))?;
    if disk_meta.dev() != fd_stat.st_dev || disk_meta.ino() != fd_stat.st_ino {
        return Err("Resolved fd path does not match open file descriptor identity".into());
    }
    let disk_ft = disk_meta.file_type();
    if (is_reg && !disk_ft.is_file()) || (is_dir && !disk_ft.is_dir()) {
        return Err("Resolved fd path type does not match open file descriptor".into());
    }

    if for_directory {
        let dir_path = if is_dir {
            canon
        } else {
            let parent = canon
                .parent()
                .ok_or_else(|| "File has no parent directory".to_string())?;
            validate_open_path(parent)?
        };
        let dmeta = fs::metadata(&dir_path)
            .map_err(|e| format!("Resolved directory target does not exist: {e}"))?;
        Ok(ResolvedFdTarget {
            path: dir_path,
            dev: dmeta.dev(),
            ino: dmeta.ino(),
            mode: dmeta.mode(),
            is_dir: true,
            executable_magic: false,
        })
    } else {
        let executable_magic = if is_reg {
            fd_has_executable_magic(raw_fd)
        } else {
            false
        };
        Ok(ResolvedFdTarget {
            path: canon,
            dev: fd_stat.st_dev,
            ino: fd_stat.st_ino,
            mode: fd_stat.st_mode,
            is_dir,
            executable_magic,
        })
    }
}

/// Safely resolve a portal Unix FD via `/proc/self/fd/<fd>`, verifying via `fstat` that it is a
/// live regular file or directory on the filesystem (not a pipe, socket, device, anon_inode,
/// deleted file, or `/proc`/`/sys`/`/dev` entry).
#[cfg(test)]
pub fn resolve_safe_fd_path(raw_fd: RawFd, for_directory: bool) -> Result<PathBuf, String> {
    resolve_safe_fd_target(raw_fd, for_directory).map(|t| t.path)
}

/// Build the `(program, args)` command line for launching a validated target.
///
/// Directories use `thanksos-explorer -- <path>` (preventing flag injection via `--` and preserving
/// arbitrary non-UTF-8 Unix paths via `OsString`).
/// Regular files and external URIs use `xdg-open <uri>` where `<uri>` is guaranteed to begin
/// with a validated scheme (`http:`, `https:`, `mailto:`, `file://`) — never `-` — because
/// freedesktop's `/usr/bin/xdg-open` shell script rejects `--` as an unknown option.
pub fn build_open_command(
    target: &ValidatedOpenTarget,
    force_dir_opener: bool,
) -> (String, Vec<OsString>) {
    match target {
        ValidatedOpenTarget::LocalPath(p) if force_dir_opener || p.is_dir() => (
            "thanksos-explorer".to_string(),
            vec![OsString::from("--"), p.as_os_str().to_os_string()],
        ),
        ValidatedOpenTarget::LocalPath(p) => (
            "xdg-open".to_string(),
            vec![OsString::from(path_to_uri(p))],
        ),
        ValidatedOpenTarget::ExternalUri(uri) => {
            ("xdg-open".to_string(), vec![OsString::from(uri)])
        }
    }
}

fn open_uri_dry_run() -> bool {
    cfg!(test)
        || thanksos_common_rs::paths::in_automation()
        || env::var("THANKSOS_FILEDIALOG_OPENURI_DRY_RUN").as_deref() == Ok("1")
}

fn launch_open_target(target: &ValidatedOpenTarget, force_dir_opener: bool) -> Result<(), String> {
    if open_uri_dry_run() {
        return Ok(());
    }
    let (prog, args) = build_open_command(target, force_dir_opener);
    let mut cmd = Command::new(&prog);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for var in DANGEROUS_LAUNCH_ENV {
        cmd.env_remove(var);
    }
    thanksos_common_rs::paths::spawn_reaped(&mut cmd)
        .map(|_| ())
        .map_err(|e| format!("Failed to spawn {prog}: {e}"))
}

fn confirm_open_target(title: &str, heading: &str, body: &str, danger: bool) -> bool {
    use x11rb::connection::Connection as _;
    if open_uri_dry_run() {
        return false;
    }
    let Ok((conn, screen_num)) = x11rb::connect(None) else {
        return false;
    };
    let Some(mut text) = thanksos_common_rs::text::TextEngine::new(None) else {
        return false;
    };
    let scale = thanksos_common_rs::monitor_scale::WindowScale::guess(&conn, screen_num, None);
    let light = thanksos_common_rs::theme::current_theme().apps_mode
        == thanksos_common_rs::theme::ThemeMode::Light;
    let root = conn.setup().roots[screen_num].root;
    let mut noop = || {};
    thanksos_common_rs::dialogs::show_confirm_dialog(
        &conn,
        screen_num,
        root,
        &mut text,
        scale,
        light,
        &thanksos_common_rs::dialogs::ConfirmOpts {
            title,
            heading,
            body,
            confirm_label: "Open",
            cancel_label: "Cancel",
            danger,
        },
        &mut noop,
    )
}

fn verify_fd_unchanged(resolved: &ResolvedFdTarget) -> Result<(), String> {
    let meta = fs::metadata(&resolved.path)
        .map_err(|e| format!("Target disappeared before launch: {e}"))?;
    if meta.dev() != resolved.dev || meta.ino() != resolved.ino {
        return Err("Target file changed after descriptor verification (TOCTOU)".into());
    }
    Ok(())
}

struct PortalOpenUri {
    shared: Arc<DaemonShared>,
}

#[allow(clippy::too_many_arguments)]
#[zbus::interface(name = "org.freedesktop.impl.portal.OpenURI")]
impl PortalOpenUri {
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        OPEN_URI_PORTAL_VERSION
    }

    #[zbus(name = "OpenURI")]
    async fn open_uri(
        &self,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(header)] hdr: zbus::message::Header<'_>,
        _handle: ObjectPath<'_>,
        _app_id: &str,
        _parent_window: &str,
        uri: &str,
        options: HashMap<String, Value<'_>>,
    ) -> zbus::fdo::Result<(u32, HashMap<String, OwnedValue>)> {
        verify_portal_sender(conn, &hdr).await?;
        self.shared.touch();
        let target = validate_open_uri(uri).map_err(zbus::fdo::Error::InvalidArgs)?;
        let ask = options.get("ask").and_then(value_as_bool).unwrap_or(false);
        if ask {
            let preview: String = uri.chars().take(180).collect();
            let ok = confirm_open_target("Open link", "Open external link?", &preview, false);
            if !ok {
                return Ok((1u32, HashMap::new()));
            }
        }
        match launch_open_target(&target, false) {
            Ok(()) => Ok((0u32, HashMap::new())),
            Err(e) => {
                eprintln!("{APP_NAME}: OpenURI launch error: {e}");
                Ok((2u32, HashMap::new()))
            }
        }
    }

    #[zbus(name = "OpenFile")]
    async fn open_file(
        &self,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(header)] hdr: zbus::message::Header<'_>,
        _handle: ObjectPath<'_>,
        _app_id: &str,
        _parent_window: &str,
        fd: Fd<'_>,
        options: HashMap<String, Value<'_>>,
    ) -> zbus::fdo::Result<(u32, HashMap<String, OwnedValue>)> {
        verify_portal_sender(conn, &hdr).await?;
        self.shared.touch();
        let resolved = resolve_safe_fd_target(fd.as_raw_fd(), false)
            .map_err(zbus::fdo::Error::InvalidArgs)?;
        let ask = options.get("ask").and_then(value_as_bool).unwrap_or(false);
        let dangerous =
            is_dangerous_executable_target(&resolved.path, resolved.mode, resolved.executable_magic);
        if ask || dangerous {
            let name = resolved
                .path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| resolved.path.display().to_string());
            let (heading, body) = if dangerous {
                (
                    format!("Open executable file \"{name}\"?"),
                    "This file is an executable, script, or application launcher. Only open it if you trust the source.".to_string(),
                )
            } else {
                (
                    format!("Open \"{name}\"?"),
                    resolved.path.display().to_string(),
                )
            };
            if !confirm_open_target("Open file", &heading, &body, dangerous) {
                return Ok((1u32, HashMap::new()));
            }
        }
        verify_fd_unchanged(&resolved).map_err(zbus::fdo::Error::Failed)?;
        match launch_open_target(&ValidatedOpenTarget::LocalPath(resolved.path), false) {
            Ok(()) => Ok((0u32, HashMap::new())),
            Err(e) => {
                eprintln!("{APP_NAME}: OpenFile launch error: {e}");
                Ok((2u32, HashMap::new()))
            }
        }
    }

    #[zbus(name = "OpenDirectory")]
    async fn open_directory(
        &self,
        #[zbus(connection)] conn: &zbus::Connection,
        #[zbus(header)] hdr: zbus::message::Header<'_>,
        _handle: ObjectPath<'_>,
        _app_id: &str,
        _parent_window: &str,
        fd: Fd<'_>,
        options: HashMap<String, Value<'_>>,
    ) -> zbus::fdo::Result<(u32, HashMap<String, OwnedValue>)> {
        verify_portal_sender(conn, &hdr).await?;
        self.shared.touch();
        let resolved = resolve_safe_fd_target(fd.as_raw_fd(), true)
            .map_err(zbus::fdo::Error::InvalidArgs)?;
        let ask = options.get("ask").and_then(value_as_bool).unwrap_or(false);
        if ask {
            let body = resolved.path.display().to_string();
            if !confirm_open_target("Open folder", "Open this folder?", &body, false) {
                return Ok((1u32, HashMap::new()));
            }
        }
        verify_fd_unchanged(&resolved).map_err(zbus::fdo::Error::Failed)?;
        match launch_open_target(&ValidatedOpenTarget::LocalPath(resolved.path), true) {
            Ok(()) => Ok((0u32, HashMap::new())),
            Err(e) => {
                eprintln!("{APP_NAME}: OpenDirectory launch error: {e}");
                Ok((2u32, HashMap::new()))
            }
        }
    }
}

// ---------------------------------------------------------------------------
// D-Bus Option Decoding & Answer Encoding
// ---------------------------------------------------------------------------

fn value_as_bool(v: &Value<'_>) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Value(inner) => value_as_bool(inner),
        _ => None,
    }
}

fn value_as_str(v: &Value<'_>) -> Option<String> {
    match v {
        Value::Str(s) => Some(s.as_str().to_string()),
        Value::Value(inner) => value_as_str(inner),
        _ => None,
    }
}

fn value_as_u32(v: &Value<'_>) -> Option<u32> {
    match v {
        Value::U32(n) => Some(*n),
        Value::I32(n) if *n >= 0 => Some(*n as u32),
        Value::U16(n) => Some(*n as u32),
        Value::U8(n) => Some(*n as u32),
        Value::Value(inner) => value_as_u32(inner),
        _ => None,
    }
}

fn value_as_path(v: &Value<'_>) -> Option<PathBuf> {
    match v {
        Value::Str(s) => {
            let cut = s.as_str().split('\0').next().unwrap_or("");
            if cut.is_empty() {
                None
            } else {
                Some(PathBuf::from(cut))
            }
        }
        Value::Array(arr) => {
            let mut bytes = Vec::new();
            for item in arr.iter() {
                if let Value::U8(b) = item {
                    if *b == 0 {
                        break;
                    }
                    bytes.push(*b);
                }
            }
            if bytes.is_empty() {
                None
            } else {
                Some(PathBuf::from(String::from_utf8_lossy(&bytes).into_owned()))
            }
        }
        Value::Value(inner) => value_as_path(inner),
        _ => None,
    }
}

fn decode_one_filter(v: &Value<'_>) -> Option<FileFilter> {
    let st = match v {
        Value::Structure(s) => s,
        Value::Value(inner) => return decode_one_filter(inner),
        _ => return None,
    };
    let fields = st.fields();
    if fields.len() < 2 {
        return None;
    }
    let name = value_as_str(&fields[0])?;
    let mut rules = Vec::new();
    let arr = match &fields[1] {
        Value::Array(a) => a,
        Value::Value(inner) => match inner.as_ref() {
            Value::Array(a) => a,
            _ => return None,
        },
        _ => return None,
    };
    for item in arr.iter() {
        let rs = match item {
            Value::Structure(s) => s,
            Value::Value(inner) => match inner.as_ref() {
                Value::Structure(s) => s,
                _ => continue,
            },
            _ => continue,
        };
        let rf = rs.fields();
        if rf.len() >= 2 {
            if let (Some(kind), Some(pat)) = (value_as_u32(&rf[0]), value_as_str(&rf[1])) {
                rules.push((kind, pat));
            }
        }
    }
    Some(FileFilter::new(name, rules))
}

fn decode_filters(v: &Value<'_>) -> Vec<FileFilter> {
    let arr = match v {
        Value::Array(a) => a,
        Value::Value(inner) => return decode_filters(inner),
        _ => return Vec::new(),
    };
    arr.iter().filter_map(decode_one_filter).collect()
}

fn decode_choices(v: &Value<'_>) -> Vec<PortalChoice> {
    let arr = match v {
        Value::Array(a) => a,
        Value::Value(inner) => return decode_choices(inner),
        _ => return Vec::new(),
    };
    let mut out = Vec::new();
    for item in arr.iter() {
        let st = match item {
            Value::Structure(s) => s,
            Value::Value(inner) => match inner.as_ref() {
                Value::Structure(s) => s,
                _ => continue,
            },
            _ => continue,
        };
        let f = st.fields();
        if f.len() < 4 {
            continue;
        }
        let (Some(id), Some(label), Some(initial)) =
            (value_as_str(&f[0]), value_as_str(&f[1]), value_as_str(&f[3]))
        else {
            continue;
        };
        let mut values = Vec::new();
        if let Value::Array(va) = &f[2] {
            for pair in va.iter() {
                if let Value::Structure(ps) = pair {
                    let pf = ps.fields();
                    if pf.len() >= 2 {
                        if let (Some(vid), Some(vlbl)) =
                            (value_as_str(&pf[0]), value_as_str(&pf[1]))
                        {
                            values.push((vid, vlbl));
                        }
                    }
                }
            }
        }
        let value = if values.is_empty() {
            if initial == "true" {
                "true".to_string()
            } else {
                "false".to_string()
            }
        } else if values.iter().any(|(vid, _)| vid == &initial) {
            initial
        } else {
            values[0].0.clone()
        };
        out.push(PortalChoice {
            id,
            label,
            values,
            value,
        });
    }
    out
}

pub fn decode_portal_request(
    kind: &str,
    title: &str,
    app_id: &str,
    parent_window: &str,
    options: &HashMap<String, Value<'_>>,
) -> DialogRequest {
    let directory = options
        .get("directory")
        .and_then(value_as_bool)
        .unwrap_or(false);
    let mode = match kind {
        "save" => DialogMode::Save,
        "savefiles" => DialogMode::SaveFiles,
        _ if directory => DialogMode::Folder,
        _ => DialogMode::Open,
    };

    let mut req = DialogRequest::new(mode);
    req.app_id = sanitize_app_id(app_id);
    req.parent_window = parent_window.to_string();
    req.title = sanitize_portal_title(title, mode);
    req.modal = options.get("modal").and_then(value_as_bool).unwrap_or(true);
    req.multiple = mode == DialogMode::Open
        && options
            .get("multiple")
            .and_then(value_as_bool)
            .unwrap_or(false);
    req.writable = options
        .get("writable")
        .and_then(value_as_bool)
        .unwrap_or(false);

    if let Some(lbl) = options.get("accept_label").and_then(value_as_str) {
        req.accept_label = sanitize_accept_label(&lbl, mode);
    }

    if matches!(mode, DialogMode::Open | DialogMode::Save) {
        if let Some(fv) = options.get("filters") {
            req.filters = decode_filters(fv);
        }
        if let Some(cur_v) = options.get("current_filter") {
            if let Some(cur_f) = decode_one_filter(cur_v) {
                if let Some(idx) = req
                    .filters
                    .iter()
                    .position(|f| f.name == cur_f.name && f.rules == cur_f.rules)
                    .or_else(|| req.filters.iter().position(|f| f.name == cur_f.name))
                {
                    req.filter_index = idx;
                } else {
                    req.filters.insert(0, cur_f);
                    req.filter_index = 0;
                }
            }
        }
    }

    if let Some(cv) = options.get("choices") {
        req.choices = decode_choices(cv);
    }

    // Never accept pre-filled current_name for OpenFile (prevents silent pre-selected theft).
    if mode != DialogMode::Open {
        if let Some(cn) = options.get("current_name").and_then(value_as_str) {
            req.current_name = sanitize_name(&cn);
        }
    }
    if let Some(cf) = options.get("current_folder").and_then(value_as_path) {
        req.current_folder = Some(cf);
    }
    if let Some(cfile) = options.get("current_file").and_then(value_as_path) {
        if mode == DialogMode::Save {
            if req.current_folder.is_none() {
                if let Some(par) = cfile.parent() {
                    req.current_folder = Some(par.to_path_buf());
                }
            }
            if req.current_name.is_empty() {
                req.current_name = sanitize_name(&cfile.to_string_lossy());
            }
        }
        req.current_file = Some(cfile);
    }

    if mode == DialogMode::SaveFiles {
        if let Some(Value::Array(arr)) = options.get("files") {
            for item in arr.iter() {
                if let Some(p) = value_as_path(item) {
                    let s = sanitize_name(&p.to_string_lossy());
                    req.files.push(if s.is_empty() {
                        "untitled".to_string()
                    } else {
                        s
                    });
                }
            }
        }
    }

    req
}

fn encode_portal_results(
    req: &DialogRequest,
    res: &DialogResult,
) -> HashMap<String, OwnedValue> {
    let mut out = HashMap::new();
    let uris: Vec<String> = res.paths.iter().map(|p| path_to_uri(p)).collect();
    if let Ok(v) = OwnedValue::try_from(Value::from(uris)) {
        out.insert("uris".to_string(), v);
    }
    if !res.choices.is_empty() {
        let pairs: Vec<(String, String)> = res.choices.clone();
        if let Ok(v) = OwnedValue::try_from(Value::from(pairs)) {
            out.insert("choices".to_string(), v);
        }
    }
    if let Some(fi) = res.filter_index {
        if let Some(flt) = req.filters.get(fi) {
            let flt_tuple: (String, Vec<(u32, String)>) = (flt.name.clone(), flt.rules.clone());
            if let Ok(v) = OwnedValue::try_from(Value::from(flt_tuple)) {
                out.insert("current_filter".to_string(), v);
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Daemon Entry Point
// ---------------------------------------------------------------------------

/// How a failed portal bus connection should end the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusStartup {
    /// Another process already owns the portal name on this same bus: exit 0.
    AlreadyOwned,
    /// Anything else (no bus, auth failure, ...): exit 1 so activation reports it.
    Failed,
}

/// Classify a connection/name-request error (exit 0 only for "name taken on this bus").
pub fn startup_bus_outcome(err: &zbus::Error) -> BusStartup {
    if matches!(err, zbus::Error::NameTaken) {
        BusStartup::AlreadyOwned
    } else {
        BusStartup::Failed
    }
}

/// How long the daemon may block in `poll()`: until the idle deadline, but at most a minute
/// (1 s while a paste job is still finishing, so its end does not push the idle exit back).
fn daemon_poll_timeout_ms(remaining: Option<Duration>, jobs_running: bool) -> i32 {
    const CAP_MS: u128 = 60_000;
    if jobs_running {
        return 1000;
    }
    match remaining {
        Some(r) => r.as_millis().clamp(10, CAP_MS) as i32,
        None => CAP_MS as i32,
    }
}

pub fn run_portal_daemon(stop: Arc<AtomicBool>) -> i32 {
    shm_surface::configure_glibc_allocator();
    let _ = i18n::reload_active_locale();

    let bname = bus_name();
    let settings = DialogSettings::open();
    // Mock URI hook is strictly isolated from production session execution.
    let mock_uri = if portal_direct_bypass_enabled() {
        env::var_os("THANKSOS_FILEDIALOG_MOCK_URI")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
    } else {
        None
    };

    let (job_tx, job_rx) = std::sync::mpsc::channel::<UiJob>();
    let shared = Arc::new(DaemonShared {
        active_count: AtomicUsize::new(0),
        active_dialogs: Mutex::new(HashMap::new()),
        last_activity: Mutex::new(Instant::now()),
        stop: stop.clone(),
        settings: settings.clone(),
        mock_uri,
        bus: bname.clone(),
        worker_busy: AtomicBool::new(false),
        worker_tx: Mutex::new(Some(job_tx)),
    });

    // Dedicated warm UI worker thread: caches FreeType TextEngine + AssetIcons across portal calls
    // so wake-to-paint latency drops to < 10 ms while staying 0 MB X11/SHM while idle!
    let shared_worker = shared.clone();
    let _ = std::thread::Builder::new()
        .name("fd-warm-ui".into())
        .spawn(move || {
            let mut cached_text: Option<TextEngine> = None;
            let mut cached_icons: Option<AssetIcons> = None;
            while let Ok(job) = job_rx.recv() {
                // Cleared on every exit path, including a panicking UI.
                let busy = BusyGuard(&shared_worker.worker_busy);
                let UiJob { req, opts, t0, reply } = job;
                let (res, panicked) = run_ui_catching(|| {
                    if cached_text.is_none() {
                        cached_text = TextEngine::new(None);
                    }
                    if cached_icons.is_none() {
                        cached_icons = Some(AssetIcons::new());
                    }
                    if let (Some(te), Some(ic)) = (cached_text.as_mut(), cached_icons.as_mut()) {
                        run_chooser_ui_with_cache(req, opts, te, ic, t0)
                    } else {
                        run_chooser_ui(req, opts)
                    }
                });
                if panicked {
                    // Caches may be half-updated: rebuild them for the next dialog.
                    cached_text = None;
                    cached_icons = None;
                }
                drop(busy);
                reply.send(res);
            }
        });

    let iface = PortalFileChooser {
        shared: shared.clone(),
    };
    let settings_iface = PortalSettings {
        shared: shared.clone(),
    };
    let open_uri_iface = PortalOpenUri {
        shared: shared.clone(),
    };
    // Claim the portal bus name FIRST (zbus always requests it with DoNotQueue): the bus itself
    // arbitrates single-instance per session bus. Only another owner on THIS bus makes us step
    // aside; a lock held by an instance on some other (e.g. private test) bus never does.
    let _dbus_conn = match zbus::blocking::connection::Builder::session()
        .and_then(|b| b.name(bname.as_str()))
        // zbus defaults to AllowReplacement|ReplaceExisting: a 2nd instance would STEAL the name.
        .map(|b| b.allow_name_replacements(false).replace_existing_names(false))
        .and_then(|b| b.serve_at(OBJECT_PATH, iface))
        .and_then(|b| b.serve_at(OBJECT_PATH, settings_iface))
        .and_then(|b| b.serve_at(OBJECT_PATH, open_uri_iface))
        .and_then(|b| b.build())
    {
        Ok(c) => c,
        Err(e) => match startup_bus_outcome(&e) {
            BusStartup::AlreadyOwned => {
                eprintln!("{APP_NAME}: {bname} already owned on this bus; exiting");
                return 0;
            }
            BusStartup::Failed => {
                eprintln!("{APP_NAME}: bus error ({bname}): {e}");
                return 1;
            }
        },
    };

    // Bus-scoped lifetime lock + control socket (a private test bus gets its own scope).
    let lock_path = fdcore::scoped_lock_path();
    let _lock = match InstanceLock::acquire_at(&lock_path, Duration::from_millis(60)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{APP_NAME}: lock error ({}): {e}", lock_path.display());
            None
        }
    };
    let sock_path = fdcore::scoped_socket_path();
    let mut line_server = if _lock.is_some() {
        LineServer::bind(&sock_path).ok().flatten()
    } else {
        // We own the bus name, so keep serving the portal; only the CLI socket is skipped.
        eprintln!("{APP_NAME}: control lock busy ({}); serving D-Bus without --status socket", lock_path.display());
        None
    };
    let keys = key_table();

    shm_surface::trim_heap();

    loop {
        if wake::stop_requested() {
            stop.store(true, Ordering::SeqCst);
        }
        if stop.load(Ordering::SeqCst) {
            break;
        }
        if let Some(ref mut srv) = line_server {
            srv.poll_once(|line, _pid| {
                let st_clone = shared.clone();
                let hook_reply = cli::serve_hook(
                    line,
                    &keys,
                    || st_clone.settings.fresh(),
                    |k, v| {
                        st_clone.settings.set_value(k, v.clone());
                        if k == "idle_minutes" {
                            st_clone.touch();
                        }
                        Ok(())
                    },
                    || {
                        let th = theme::current_theme();
                        let mode_s = if th.apps_mode == ThemeMode::Light {
                            "light"
                        } else {
                            "dark"
                        };
                        let dlgs: Vec<serde_json::Value> = st_clone
                            .active_dialogs
                            .lock()
                            .map(|g| {
                                g.values()
                                    .map(|d| {
                                        json!({
                                            "mode": d.mode,
                                            "title": d.title,
                                            "app_id": d.app_id,
                                        })
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        let mut m = serde_json::Map::new();
                        m.insert("bus_name".into(), json!(st_clone.bus));
                        m.insert("version".into(), json!(PORTAL_VERSION));
                        m.insert("theme".into(), json!(mode_s));
                        m.insert("theme_which".into(), json!("apps"));
                        m.insert("dialogs".into(), json!(dlgs));
                        m.insert("idle_quit_in_s".into(), json!(st_clone.idle_remaining_secs()));
                        m
                    },
                );
                if let Some(reply) = hook_reply {
                    return Some(reply);
                }
                if line == "PING" {
                    return None;
                }
                if line == "QUIT" {
                    shared.cancel_all();
                    stop.store(true, Ordering::SeqCst);
                    return Some("OK".to_string());
                }
                Some("ERR unknown command".to_string())
            });
        }

        if stop.load(Ordering::SeqCst) {
            break;
        }

        // 30-minute idle auto-exit (paused while any dialog is open or a paste is still running)
        let busy =
            shared.active_count.load(Ordering::SeqCst) > 0 || crate::file_jobs::running() > 0;
        let limit = shared.idle_timeout();
        let remaining = if busy {
            // Wake once per idle period, so the exit after the last dialog closes is on time.
            limit
        } else {
            match limit {
                Some(limit) => {
                    let elapsed = shared
                        .last_activity
                        .lock()
                        .map(|t| t.elapsed())
                        .unwrap_or_default();
                    if elapsed >= limit {
                        break;
                    }
                    Some(limit - elapsed)
                }
                None => None,
            }
        };

        // Block on the control socket and the signal eventfd; the idle deadline (re-checked at
        // least once a minute, so a dialog that just closed or an edited setting is noticed)
        // is the only timer. Was a 40 ms sleep loop that re-read the settings file every tick.
        let mut fds = vec![wake::signal_fd()];
        if let Some(ref srv) = line_server {
            fds.push(srv.listener_fd());
            fds.extend(srv.client_fds());
        }
        let timeout = if wake::signal_fd() < 0 {
            wake::FALLBACK_POLL_MS
        } else {
            daemon_poll_timeout_ms(remaining, crate::file_jobs::running() > 0)
        };
        wake::poll_in(&fds, timeout);
    }

    shared.cancel_all();
    crate::file_jobs::wait_for_all();
    0
}

/// Format a portal `org.freedesktop.portal.Request::Response` signal payload as JSON matching `run.py --try`.
pub fn format_try_response(code: u32, results: &HashMap<String, OwnedValue>) -> serde_json::Value {
    let mut out_map = serde_json::Map::new();
    for (k, v) in results {
        let jv = if k == "uris" {
            let uris: Vec<String> = Vec::<String>::try_from(v.clone()).unwrap_or_default();
            json!(uris)
        } else if let Ok(s) = String::try_from(v.clone()) {
            json!(s)
        } else if let Ok(b) = bool::try_from(v.clone()) {
            json!(b)
        } else if let Ok(n) = u32::try_from(v.clone()) {
            json!(n)
        } else {
            json!(format!("{v:?}"))
        };
        out_map.insert(k.clone(), jv);
    }
    json!({
        "code": code,
        "results": out_map,
    })
}

/// CLI `--try open|save|folder|multi`: call `org.freedesktop.portal.FileChooser` over the session
/// D-Bus and print the portal `Response` JSON (refused in automation sessions unless
/// `THANKSOS_FILEDIALOG_TRY_OK` is set).
pub fn run_try_dialog(kind: &str) -> i32 {
    let _ = i18n::reload_active_locale();
    if !matches!(kind, "open" | "save" | "folder" | "multi") {
        eprintln!("{APP_NAME}: --try expects open|save|folder|multi");
        return cli::USAGE;
    }
    let try_ok = env::var("THANKSOS_FILEDIALOG_TRY_OK")
        .map(|v| !v.is_empty())
        .unwrap_or(false);
    if thanksos_common_rs::paths::in_automation() && !try_ok {
        eprintln!("{APP_NAME}: --try opens a dialog on the screen; refused from an automation session");
        return cli::REFUSED;
    }

    let conn = match zbus::blocking::Connection::session() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{APP_NAME}: cannot connect to session D-Bus: {e}");
            return cli::REFUSED;
        }
    };
    let unique = conn
        .unique_name()
        .map(|n| n.as_str().trim_start_matches(':').replace('.', "_"))
        .unwrap_or_else(|| "client".to_string());
    let token = format!("fdtry{}", std::process::id());
    let req_path = format!("/org/freedesktop/portal/desktop/request/{unique}/{token}");

    // Subscribe to Response signal on the expected request handle BEFORE invoking OpenFile/SaveFile
    let req_proxy = match zbus::blocking::Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        req_path.as_str(),
        "org.freedesktop.portal.Request",
    ) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{APP_NAME}: failed to create portal Request proxy: {e}");
            return cli::REFUSED;
        }
    };
    let mut signals = match req_proxy.receive_signal("Response") {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{APP_NAME}: failed to subscribe to portal Response signal: {e}");
            return cli::REFUSED;
        }
    };

    let fc_proxy = match zbus::blocking::Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.FileChooser",
    ) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{APP_NAME}: failed to create FileChooser portal proxy: {e}");
            return cli::REFUSED;
        }
    };

    let mut opts: HashMap<&str, Value<'_>> = HashMap::new();
    opts.insert("handle_token", Value::Str(token.as_str().into()));
    if kind == "folder" {
        opts.insert("directory", Value::Bool(true));
    }
    if kind == "multi" {
        opts.insert("multiple", Value::Bool(true));
    }
    let save_filters: Vec<(String, Vec<(u32, String)>)>;
    if kind == "save" {
        opts.insert("current_name", Value::Str("New Text Document.txt".into()));
        save_filters = vec![
            (
                i18n::tr("Text Documents").to_string(),
                vec![(0u32, "*.txt".to_string())],
            ),
            (i18n::tr("All Files").to_string(), vec![(0u32, "*".to_string())]),
        ];
        opts.insert("filters", Value::from(save_filters));
    }

    let (method, title) = match kind {
        "save" => ("SaveFile", i18n::tr("Save As")),
        "folder" => ("OpenFile", i18n::tr("Select Folder")),
        _ => ("OpenFile", i18n::tr("Open")),
    };

    let call_res: zbus::Result<zbus::zvariant::OwnedObjectPath> =
        fc_proxy.call(method, &("", title, opts));
    if let Err(e) = call_res {
        eprintln!("{APP_NAME}: portal {method} call failed: {e}");
        return cli::REFUSED;
    }

    if let Some(msg) = signals.next() {
        match msg.body().deserialize::<(u32, HashMap<String, OwnedValue>)>() {
            Ok((code, results)) => {
                let out = format_try_response(code, &results);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&out).unwrap_or_else(|_| "{}".into())
                );
                return cli::OK;
            }
            Err(e) => {
                eprintln!("{APP_NAME}: failed to decode portal Response: {e}");
                return cli::REFUSED;
            }
        }
    }

    eprintln!("{APP_NAME}: portal closed without Response");
    cli::REFUSED
}

#[cfg(test)]
#[path = "../tests/unit/src/portal__tests.rs"]
mod tests;
