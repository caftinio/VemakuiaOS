//! `thanksos-greeter-rs`: Native Rust LightDM Login Greeter with 1:1 THANKSOS Lock/Login Screen parity.
//!
//! Features:
//! - Exact 1:1 Lock/Login Screen look (`default_picture` beams & glow or wallpaper + 1/8 acrylic
//!   blur/dim scrim, bottom-left 120px Arial clock & date curtain sliding smoothly up to centered
//!   192px circular avatar + username + password box with reveal-eye, Caps Lock tooltip, submit
//!   arrow, bottom-left user list switcher, bottom-right Layout / Network / Session / Accessibility
//!   / Power controls & menus, and canonical strict 90-degree sharp 3x3 THANKSOS emblem via
//!   `thanksos_common_rs::dialogs::draw_thanksos_logo_3x3`).
//! - Real LightDM greeter protocol (`liblightdm-gobject-1.so.0` via `dlopen`, fail-closed safe)
//!   + `--preview` / `--test-mode` / `--demo` using `MockBackend` (never touches live LightDM!).
//! - Zero-flicker banded MIT-SHM + offscreen X11 `Pixmap` atomic `copy_area` presentation
//!   (`~10 MB` RSS even at full 4K 3840x2160, `< 15 ms` startup) and HiDPI `CursorManager`.

mod artwork;
mod conf;
pub mod ldm;
mod render;
mod xkb;

use std::env;
use std::fs;
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::{Duration, Instant};

use thanksos_common_rs::cli::{self, KeySpec, KeyTable};
use thanksos_common_rs::i18n::{self};
use thanksos_common_rs::ipc;
use thanksos_common_rs::paths::{self, XdgKind};
use thanksos_common_rs::shm_surface::{
    self, detect_scale_strict, PhysicalKeys, XK_ESCAPE, XK_RETURN, XK_SPACE,
};
use thanksos_common_rs::text::{TextEngine, TextMode};
use thanksos_common_rs::xcursor::{CursorKind, CursorManager};
use serde_json::json;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, BackPixmap, ConfigureWindowAux, ConnectionExt, CreateGCAux, CreateWindowAux,
    EventMask, Gcontext, Gravity, InputFocus, KeyButMask, PropMode, StackMode, Window, WindowClass,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as WrapperConnectionExt;

use crate::conf::{GreeterConfig, GreeterTheme, ScaleSetting};
use crate::ldm::{
    GreeterBackend, LdmEvent, MockBackend, ThanksOSDmBackend, PowerAction, RealLightDmBackend,
    SecretBuf,
};
use crate::render::{
    phrase_for, BandPresenter, GreeterAssets, GreeterModel, GreeterPhrase, OpenMenu, ViewState,
};
use crate::xkb::{CtrlShiftChord, ScreenOutput, XkbHandle};

const EXIT_OK: i32 = 0;
const EXIT_FAIL: i32 = 1;
const EXIT_USAGE: i32 = 2;
const EXIT_GUARD: i32 = 3;

const XK_BACKSPACE: u32 = 0xff08;
const XK_DELETE: u32 = 0xffff;
const XK_KP_DELETE: u32 = 0xff9f;
const XK_KP_ENTER: u32 = 0xff8d;
const XK_UP: u32 = 0xff52;
const XK_DOWN: u32 = 0xff54;
const XK_PAGE_UP: u32 = 0xff55;
const XK_PAGE_DOWN: u32 = 0xff56;
const XK_CAPS_LOCK: u32 = 0xffe5;
const XK_NUM_LOCK: u32 = 0xff7f;
const XK_ALT_L: u32 = 0xffe9;
const XK_ALT_R: u32 = 0xffea;
const XK_SUPER_L: u32 = 0xffeb;
const XK_SUPER_R: u32 = 0xffec;
const XK_MENU: u32 = 0xff67;
const XK_ISO_LEVEL3_SHIFT: u32 = 0xfe03;

static STOP: AtomicBool = AtomicBool::new(false);
/// Write end of the signal self-pipe: a signal wakes the main `poll()` at once (no timed polling).
static SIG_WAKE_FD: AtomicI32 = AtomicI32::new(-1);

extern "C" fn on_sig(_: libc::c_int) {
    STOP.store(true, Ordering::SeqCst);
    let fd = SIG_WAKE_FD.load(Ordering::SeqCst);
    if fd >= 0 {
        let b = 1u8;
        // SAFETY: `write(2)` is async-signal-safe; the pipe is non-blocking.
        unsafe {
            let _ = libc::write(fd, (&b as *const u8).cast::<libc::c_void>(), 1);
        }
    }
}

/// Non-blocking CLOEXEC self-pipe for signal wake-ups: `(read_fd, write_fd)`.
fn signal_wake_pipe() -> Option<(i32, i32)> {
    let mut fds = [-1 as libc::c_int; 2];
    // SAFETY: `pipe2` writes two descriptors into the provided 2-element array.
    let rc = unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) };
    (rc == 0).then_some((fds[0], fds[1]))
}

/// Point libXcursor at the configured theme / size before any cursor is loaded.
/// `cursor-size` is in logical pixels, so it follows the HiDPI scale.
fn apply_cursor_env(cfg: &GreeterConfig, scale: f32) {
    if !cfg.cursor_theme.trim().is_empty() {
        env::set_var("XCURSOR_THEME", cfg.cursor_theme.trim());
    }
    match cfg.cursor_size {
        conf::CursorSizeSetting::Fixed(px) => {
            let phys = ((px as f32) * scale.max(1.0)).round().clamp(16.0, 256.0) as u32;
            env::set_var("XCURSOR_SIZE", phys.to_string());
        }
        conf::CursorSizeSetting::Auto => env::remove_var("XCURSOR_SIZE"),
    }
}

/// Overwrite a plain-text password copy (including spare capacity) with zeros before freeing.
fn zeroize_string(s: String) {
    let mut bytes = s.into_bytes();
    for b in bytes.iter_mut() {
        // SAFETY: `b` is a valid, aligned `&mut u8`; the volatile write keeps the wipe from
        // being optimized away as a dead store.
        unsafe { std::ptr::write_volatile(b, 0) };
    }
    for slot in bytes.spare_capacity_mut() {
        unsafe { std::ptr::write_volatile(slot.as_mut_ptr(), 0) };
    }
    std::sync::atomic::compiler_fence(Ordering::SeqCst);
    bytes.clear();
}

fn log_msg(msg: &str) {
    eprintln!("thanksos-greeter-rs: {msg}");
}

// ---------------------------------------------------------------------------
// Slide animation helper (OutCubic, 300 ms up / 220 ms down, 1:1 with lockui.py)
// ---------------------------------------------------------------------------

struct SlideAnim {
    active: bool,
    start_val: f32,
    end_val: f32,
    started_at: Instant,
    duration_ms: f32,
}

impl Default for SlideAnim {
    fn default() -> Self {
        Self {
            active: false,
            start_val: 0.0,
            end_val: 0.0,
            started_at: Instant::now(),
            duration_ms: 300.0,
        }
    }
}

impl SlideAnim {
    fn start(&mut self, from: f32, to: f32) {
        if (from - to).abs() < 1e-3 {
            self.active = false;
            return;
        }
        self.active = true;
        self.start_val = from;
        self.end_val = to;
        self.started_at = Instant::now();
        self.duration_ms = if to > from { 300.0 } else { 220.0 };
    }

    fn stop(&mut self) {
        self.active = false;
    }

    fn step(&mut self) -> Option<f32> {
        if !self.active {
            return None;
        }
        let t = (self.started_at.elapsed().as_secs_f32() * 1000.0 / self.duration_ms).clamp(0.0, 1.0);
        // QEasingCurve::OutCubic: 1 - (1 - t)^3
        let eased = 1.0 - (1.0 - t).powi(3);
        let val = self.start_val + (self.end_val - self.start_val) * eased;
        if t >= 1.0 {
            self.active = false;
            Some(self.end_val)
        } else {
            Some(val)
        }
    }
}

// ---------------------------------------------------------------------------
// Controller: owns backend, secret buffer, state transitions, and input handling
// ---------------------------------------------------------------------------

struct Controller<B: GreeterBackend> {
    backend: B,
    model: GreeterModel,
    pw: SecretBuf,
    waiting_prompt: bool,
    pending_submit: bool,
    said_before: String,
    in_signin_auth: bool,
    autologin_cancelled: bool,
    starting: bool,
    preview_mode: bool,
    chord: CtrlShiftChord,
    anim: SlideAnim,
    last_activity: Instant,
    pending_session_user: Option<(String, Instant)>,
    should_exit_ok: bool,
    ui_state_path: Option<PathBuf>,
    last_state_json: String,
    /// The display-manager link is gone: the greeter must wipe and exit.
    disconnected: bool,
    /// The current attempt was started by the autologin timer (failures get their own text).
    autologin_attempt: bool,
    /// When the view entered `Busy` (drives the stuck-PAM watchdog).
    busy_since: Option<Instant>,
}

impl<B: GreeterBackend> Controller<B> {
    fn new(backend: B, model: GreeterModel, preview_mode: bool, ui_state_path: Option<PathBuf>) -> Self {
        Self {
            backend,
            model,
            pw: SecretBuf::new(),
            waiting_prompt: true,
            pending_submit: false,
            said_before: String::new(),
            in_signin_auth: false,
            autologin_cancelled: false,
            starting: false,
            preview_mode,
            chord: CtrlShiftChord::default(),
            anim: SlideAnim::default(),
            last_activity: Instant::now(),
            pending_session_user: None,
            should_exit_ok: false,
            ui_state_path,
            last_state_json: String::new(),
            disconnected: false,
            autologin_attempt: false,
            busy_since: None,
        }
    }

    fn init_backend(&mut self) -> Result<(), String> {
        let resettable = self.model.cfg.resettable;
        let hints = self.backend.connect(resettable).map_err(|e| e.to_string())?;
        if !self.preview_mode {
            log_msg(&format!(
                "connected (default session {:?}, lock {}, select {:?})",
                hints.default_session, hints.lock_hint, hints.select_user
            ));
        }
        self.load_users_and_sessions(&hints);
        self.refresh_power_items();
        Ok(())
    }

    fn load_users_and_sessions(&mut self, hints: &ldm::GreeterHints) {
        let users = if hints.hide_users {
            Vec::new()
        } else {
            self.backend.users()
        };
        let names: Vec<String> = users.iter().map(|u| u.name.clone()).collect();
        let signed_in: Vec<String> = users
            .iter()
            .filter(|u| u.logged_in)
            .map(|u| u.name.clone())
            .collect();
        let times = if users.len() > 1 {
            self.backend.login_times(&names)
        } else {
            Default::default()
        };
        let cached = if self.preview_mode {
            String::new()
        } else {
            conf::load_last_user()
        };
        let (chosen, _why) = conf::choose_user(
            &names,
            &hints.select_user,
            &hints.autologin_user,
            hints.autologin_timeout,
            &times,
            &cached,
            &signed_in,
        );
        self.model.manual = hints.hide_users || hints.show_manual_login || users.is_empty();
        self.model.sel = names
            .iter()
            .position(|n| n == &chosen)
            .map(|i| i as i32)
            .unwrap_or(-1);
        self.model.users = users;

        let sessions = self.backend.sessions();
        let preferred = if !self.model.cfg.session.is_empty() {
            self.model.cfg.session.as_str()
        } else if !hints.default_session.is_empty() {
            hints.default_session.as_str()
        } else {
            ""
        };
        self.model.session_index = sessions
            .iter()
            .position(|s| s.key == preferred)
            .unwrap_or(0);
        self.model.sessions = sessions;
    }

    fn refresh_power_items(&mut self) {
        let mut items = Vec::new();
        for act in [
            PowerAction::Suspend,
            PowerAction::Shutdown,
            PowerAction::Restart,
        ] {
            if self.backend.can_power(act) {
                items.push(act);
            }
        }
        self.model.power_items = items;
    }

    fn selected_user_name(&self) -> Option<String> {
        if self.model.sel >= 0 && (self.model.sel as usize) < self.model.users.len() {
            Some(self.model.users[self.model.sel as usize].name.clone())
        } else {
            None
        }
    }

    fn placeholder(locale: &str, text: &str, secret: bool) -> String {
        let t = text.trim().trim_end_matches(':').trim();
        let low = t.to_ascii_lowercase();
        if secret && matches!(low.as_str(), "password" | "пароль" | "") {
            return phrase_for(locale, GreeterPhrase::Password).to_string();
        }
        if !secret && matches!(low.as_str(), "login" | "username" | "user name" | "") {
            return phrase_for(locale, GreeterPhrase::UserName).to_string();
        }
        t.to_string()
    }

    fn wipe_secret(&mut self) {
        self.pw.wipe();
        self.pending_submit = false;
        self.model.select_all = false;
        self.model.dots = 0;
        self.drop_revealed();
    }

    /// Hide the revealed password and zero its plain-text copy before freeing it.
    fn drop_revealed(&mut self) {
        if let Some(old) = self.model.revealed_text.take() {
            zeroize_string(old);
        }
    }

    fn sync_reveal(&mut self) {
        if self.model.revealed_text.is_some() {
            if self.pw.is_empty() || !self.model.secret {
                self.drop_revealed();
            } else {
                let fresh = self.pw.as_str().to_string();
                if let Some(old) = self.model.revealed_text.replace(fresh) {
                    zeroize_string(old);
                }
            }
        }
    }

    fn start_auth(&mut self) {
        self.cancel_autologin();
        self.wipe_secret();
        self.model.text.clear();
        self.model.message.clear();
        self.said_before.clear();
        if self.model.sel >= 0 {
            self.model.prompt =
                phrase_for(&self.model.locale_code, GreeterPhrase::Password).to_string();
            self.model.secret = true;
        } else {
            self.model.prompt =
                phrase_for(&self.model.locale_code, GreeterPhrase::UserName).to_string();
            self.model.secret = false;
        }
        self.waiting_prompt = true;
        self.pending_submit = false;
        if self.backend.in_authentication() {
            let _ = self.backend.cancel_authentication();
        }
        let user = self.selected_user_name();
        self.autologin_attempt = false;
        match self.backend.authenticate(user.as_deref()) {
            Ok(()) => {
                self.in_signin_auth = true;
            }
            Err(e) => {
                let head = phrase_for(&self.model.locale_code, GreeterPhrase::CantStartSignin);
                self.show_notice(&format!("{head}\n{e}"));
            }
        }
    }

    fn cancel_auth(&mut self) {
        self.wipe_secret();
        self.pending_submit = false;
        self.in_signin_auth = false;
        let _ = self.backend.cancel_authentication();
    }

    fn show_notice(&mut self, msg: &str) {
        self.wipe_secret();
        self.model.notice = msg.to_string();
        self.model.state = ViewState::Notice;
        self.model.open_menu = OpenMenu::None;
    }

    /// Disarm the autologin timer. The IPC round trip happens once, never per key press.
    fn cancel_autologin(&mut self) {
        if self.autologin_cancelled {
            return;
        }
        self.autologin_cancelled = true;
        if self.backend.hints().autologin_timeout > 0 {
            self.backend.cancel_autologin();
        }
    }

    fn lift(&mut self, instant: bool) {
        self.cancel_autologin();
        if self.model.state == ViewState::Lock {
            self.model.state = ViewState::Signin;
        }
        if instant {
            self.anim.stop();
            self.model.slide = 1.0;
        } else {
            self.anim.start(self.model.slide, 1.0);
        }
        if !self.in_signin_auth && self.model.state == ViewState::Signin {
            self.start_auth();
        }
        self.touch();
    }

    fn back_to_clock(&mut self) {
        self.cancel_auth();
        self.model.open_menu = OpenMenu::None;
        self.model.message.clear();
        self.model.notice.clear();
        self.model.hover = None;
        self.model.pressed = None;
        self.model.state = ViewState::Lock;
        self.anim.start(self.model.slide, 0.0);
    }

    fn touch(&mut self) {
        self.last_activity = Instant::now();
    }

    fn submit(&mut self) {
        if self.model.state != ViewState::Signin {
            return;
        }
        if self.waiting_prompt {
            self.pending_submit = true;
            self.model.state = ViewState::Busy;
            return;
        }
        self.model.state = ViewState::Busy;
        if !self.model.message.is_empty() {
            self.said_before = self.model.message.clone();
        }
        self.model.message.clear();
        self.drop_revealed();

        let res = if self.model.secret {
            self.backend.respond_secret(&mut self.pw)
        } else {
            self.backend.respond_text(&self.model.text)
        };
        self.wipe_secret();
        self.model.text.clear();
        if let Err(e) = res {
            let head = phrase_for(&self.model.locale_code, GreeterPhrase::CantSignIn);
            self.show_notice(&format!("{head}\n{e}"));
        }
    }

    fn ok(&mut self) {
        self.model.state = ViewState::Signin;
        self.model.notice.clear();
        self.start_auth();
    }

    fn type_char(&mut self, ch: char) {
        if self.model.state != ViewState::Signin || ch.is_control() {
            return;
        }
        if std::mem::take(&mut self.model.select_all) {
            // Typing over a selection replaces it; a revealed password stays revealed.
            let keep_reveal = self.model.revealed_text.is_some();
            self.clear_input();
            if keep_reveal && self.model.secret {
                self.model.revealed_text = Some(String::new());
            }
        }
        if self.model.secret {
            self.pw.push_char(ch);
            self.model.dots = self.pw.len_chars();
            self.sync_reveal();
        } else if self.model.text.chars().count() < 256 {
            self.model.text.push(ch);
        }
    }

    fn backspace(&mut self) {
        if std::mem::take(&mut self.model.select_all) {
            self.clear_input();
            return;
        }
        if self.model.secret {
            self.pw.pop_char();
            self.model.dots = self.pw.len_chars();
            self.sync_reveal();
        } else {
            self.model.text.pop();
        }
    }

    fn clear_input(&mut self) {
        self.wipe_secret();
        self.model.text.clear();
    }

    /// Ctrl+A: select the whole field (only when it has content), like any text box.
    fn select_all(&mut self) {
        let has_content = if self.model.secret {
            !self.pw.is_empty()
        } else {
            !self.model.text.is_empty()
        };
        self.model.select_all = has_content;
    }

    fn toggle_reveal(&mut self) {
        if !self.model.secret || self.pw.is_empty() {
            self.drop_revealed();
            return;
        }
        if self.model.revealed_text.is_some() {
            self.drop_revealed();
        } else {
            self.model.revealed_text = Some(self.pw.as_str().to_string());
        }
    }

    fn selected_session_key(&self, user: &str) -> Option<String> {
        if let Some(s) = self.model.sessions.get(self.model.session_index) {
            return Some(s.key.clone());
        }
        if !self.model.cfg.session.is_empty() {
            return Some(self.model.cfg.session.clone());
        }
        if let Some(u) = self.model.users.iter().find(|u| u.name == user) {
            if !u.session.is_empty() {
                return Some(u.session.clone());
            }
        }
        let def = self.backend.hints().default_session;
        if def.is_empty() { None } else { Some(def) }
    }

    fn start_session(&mut self, user: &str) {
        if self.starting {
            return;
        }
        self.starting = true;
        let sess = self.selected_session_key(user);
        if let Err(e) = self.backend.start_session(sess.as_deref()) {
            self.starting = false;
            let head = phrase_for(&self.model.locale_code, GreeterPhrase::CantStartSession);
            self.show_notice(&format!("{head}\n{e}"));
            return;
        }
        if !self.preview_mode {
            conf::save_last_user(user);
            if !self.model.cfg.resettable {
                self.should_exit_ok = true;
            }
        } else {
            // In preview mode, show Welcome briefly and stay interactive
            self.starting = false;
        }
    }

    fn open_sessions_text(&self, action: PowerAction) -> String {
        let names: Vec<String> = self
            .model
            .users
            .iter()
            .filter(|u| u.logged_in)
            .map(|u| {
                if u.display_name.is_empty() {
                    u.name.clone()
                } else {
                    u.display_name.clone()
                }
            })
            .collect();
        render::open_sessions_text(&self.model.locale_code, &names, action)
    }

    fn do_power(&mut self, action: PowerAction) {
        if action != PowerAction::Suspend {
            self.cancel_auth();
            self.model.state = ViewState::Bye;
            self.model.bye_text = match action {
                PowerAction::Shutdown => {
                    phrase_for(&self.model.locale_code, GreeterPhrase::ShuttingDown).to_string()
                }
                PowerAction::Restart => {
                    phrase_for(&self.model.locale_code, GreeterPhrase::Restarting).to_string()
                }
                PowerAction::Suspend => String::new(),
            };
        }
        match self.backend.do_power(action) {
            Ok(()) => {
                if action == PowerAction::Suspend {
                    self.back_to_clock();
                }
            }
            Err(e) => {
                self.model.state = ViewState::Signin;
                let why = if e.auth_refused {
                    self.open_sessions_text(action)
                } else {
                    e.message
                };
                let head = render::power_failed_text(&self.model.locale_code, action);
                self.show_notice(&format!("{head}\n{why}"));
            }
        }
    }

    fn pump_backend(&mut self) -> bool {
        let mut dirty = false;
        for ev in self.backend.pump_events() {
            dirty = true;
            match ev {
                LdmEvent::Prompt { text, secret } => {
                    let first = self.waiting_prompt;
                    self.waiting_prompt = false;
                    let new_prompt = Self::placeholder(&self.model.locale_code, &text, secret);
                    if (!first || (new_prompt != self.model.prompt || secret != self.model.secret))
                        && !(first && secret && self.model.secret)
                    {
                        self.wipe_secret();
                        self.model.text.clear();
                    }
                    self.model.prompt = new_prompt;
                    self.model.secret = secret;
                    if self.model.state == ViewState::Busy {
                        self.model.state = ViewState::Signin;
                    }
                    if self.pending_submit {
                        self.pending_submit = false;
                        self.submit();
                    }
                }
                LdmEvent::Message { text, is_error } => {
                    if is_error && !self.preview_mode {
                        log_msg(&format!("PAM error: {}", text.trim()));
                    }
                    let clean: String = text
                        .chars()
                        .filter(|&c| !c.is_control() || c == '\n')
                        .collect();
                    let new_lines: Vec<String> = clean
                        .lines()
                        .map(|l| l.trim().chars().take(200).collect::<String>())
                        .filter(|l| !l.is_empty())
                        .collect();
                    if !new_lines.is_empty() {
                        let mut combined: Vec<String> = self
                            .model
                            .message
                            .lines()
                            .map(String::from)
                            .collect();
                        combined.extend(new_lines);
                        let start = combined.len().saturating_sub(4);
                        self.model.message = combined[start..].join("\n");
                    }
                }
                LdmEvent::AuthComplete => {
                    self.in_signin_auth = false;
                    let was_autologin = std::mem::take(&mut self.autologin_attempt);
                    if !self.backend.is_authenticated() && was_autologin {
                        // Nobody typed a password: never claim it was wrong.
                        self.wipe_secret();
                        self.model.text.clear();
                        self.said_before.clear();
                        self.model.message.clear();
                        let msg =
                            phrase_for(&self.model.locale_code, GreeterPhrase::AutologinFailed);
                        self.show_notice(msg);
                    } else if self.backend.is_authenticated() {
                        let user = self.backend.authentication_user();
                        self.model.state = ViewState::Welcome;
                        self.pending_session_user =
                            Some((user, Instant::now() + Duration::from_millis(60)));
                    } else {
                        self.wipe_secret();
                        self.model.text.clear();
                        let default_msg = if self.model.sel >= 0 {
                            phrase_for(&self.model.locale_code, GreeterPhrase::WrongPassword)
                        } else {
                            phrase_for(&self.model.locale_code, GreeterPhrase::WrongNameOrPassword)
                        };
                        let msg = if !self.model.message.is_empty() {
                            self.model.message.clone()
                        } else if !self.said_before.is_empty() {
                            format!("{default_msg}\n{}", self.said_before)
                        } else {
                            String::new()
                        };
                        self.said_before.clear();
                        if self.model.sel >= 0 {
                            self.model.state = ViewState::Wrong;
                            self.model.message = msg;
                        } else {
                            self.model.notice = if msg.is_empty() {
                                default_msg.to_string()
                            } else {
                                msg
                            };
                            self.model.state = ViewState::Notice;
                        }
                    }
                }
                LdmEvent::AutologinExpired => {
                    if !self.autologin_cancelled
                        && !self.in_signin_auth
                        && !self.starting
                        && self.model.state == ViewState::Lock
                    {
                        self.autologin_attempt = true;
                        if self.backend.authenticate_autologin().is_err() {
                            self.autologin_attempt = false;
                        }
                    }
                }
                LdmEvent::Idle | LdmEvent::Reset => {
                    self.cancel_auth();
                    self.starting = false;
                    self.anim.stop();
                    self.model.state = ViewState::Lock;
                    self.model.slide = 0.0;
                    self.model.open_menu = OpenMenu::None;
                    self.model.message.clear();
                    self.model.notice.clear();
                    let hints = self.backend.hints();
                    self.load_users_and_sessions(&hints);
                    self.refresh_power_items();
                }
                LdmEvent::Disconnected => {
                    if !self.preview_mode {
                        log_msg("display manager closed the connection; exiting");
                    }
                    self.wipe_secret();
                    self.model.text.clear();
                    self.pending_session_user = None;
                    self.disconnected = true;
                }
            }
        }
        if let Some((ref user, when)) = self.pending_session_user {
            if Instant::now() >= when {
                let u = user.clone();
                self.pending_session_user = None;
                self.start_session(&u);
                dirty = true;
            }
        }
        dirty
    }

    /// Escape while `Busy`: back out of a sign-in stuck waiting on PAM (sends CancelAuth).
    fn cancel_busy(&mut self) -> bool {
        if self.model.state != ViewState::Busy || self.starting {
            return false;
        }
        self.back_to_clock();
        self.touch();
        true
    }

    /// Track how long the view has sat in `Busy`; a PAM module that never answers (offline
    /// directory, fingerprint reader) must not trap the user. Returns true when it fired.
    fn busy_watchdog(&mut self) -> bool {
        if self.model.state != ViewState::Busy {
            self.busy_since = None;
            return false;
        }
        let since = *self.busy_since.get_or_insert_with(Instant::now);
        if since.elapsed() < BUSY_WATCHDOG {
            return false;
        }
        self.busy_since = None;
        self.cancel_auth();
        let msg = phrase_for(&self.model.locale_code, GreeterPhrase::SigninTimedOut);
        self.show_notice(msg);
        true
    }

    /// Earliest controller deadline: the delayed session start, the Busy watchdog, or the idle
    /// return to the clock.
    fn next_deadline(&self, idle_timeout_live: bool) -> Option<Instant> {
        let mut dl = self.pending_session_user.as_ref().map(|(_, when)| *when);
        if let Some(since) = self.busy_since {
            let wd = since + BUSY_WATCHDOG;
            dl = Some(dl.map_or(wd, |d| d.min(wd)));
        }
        if idle_timeout_live
            && matches!(
                self.model.state,
                ViewState::Signin | ViewState::Wrong | ViewState::Notice
            )
        {
            let idle = self.last_activity + Duration::from_secs(self.model.cfg.idle_seconds as u64);
            dl = Some(dl.map_or(idle, |d| d.min(idle)));
        }
        dl
    }

    fn set_layout(&mut self, group: usize, xkb_h: Option<&XkbHandle>) {
        if group >= self.model.layout_codes.len() {
            return;
        }
        if let Some(xh) = xkb_h {
            xh.lock_group(group);
        }
        self.model.layout_index = group;
        self.model.layout_label = xkb::layout_label(&self.model.layout_codes[group]);
    }

    fn next_layout(&mut self, xkb_h: Option<&XkbHandle>) {
        if self.model.layout_codes.len() > 1 {
            let next = (self.model.layout_index + 1) % self.model.layout_codes.len();
            self.set_layout(next, xkb_h);
        }
    }

    fn sync_xkb(&mut self, xkb_h: Option<&XkbHandle>) -> bool {
        let Some(xh) = xkb_h else {
            return false;
        };
        let (group, caps) = xh.kbd_state();
        let g = if group < self.model.layout_codes.len() {
            group
        } else {
            0
        };
        let label = self
            .model
            .layout_codes
            .get(g)
            .map(|c| xkb::layout_label(c))
            .unwrap_or_else(|| self.model.layout_label.clone());
        if label != self.model.layout_label
            || caps != self.model.caps
            || g != self.model.layout_index
        {
            self.model.layout_label = label;
            self.model.caps = caps;
            self.model.layout_index = g;
            return true;
        }
        false
    }

    fn on_key_press(
        &mut self,
        keycode: u8,
        state: KeyButMask,
        pkeys: &PhysicalKeys,
        xkb_h: Option<&XkbHandle>,
    ) -> bool {
        let (shift, ctrl, alt, caps_mod) = xkb::mod_flags(state);
        let base_ks = pkeys.group0_keysym(keycode);
        self.cancel_autologin();

        // Track Ctrl+Shift chord on press
        if self.chord.on_press(base_ks) {
            return false;
        }
        if matches!(
            base_ks,
            XK_ALT_L
                | XK_ALT_R
                | XK_SUPER_L
                | XK_SUPER_R
                | XK_CAPS_LOCK
                | XK_NUM_LOCK
                | XK_MENU
                | XK_ISO_LEVEL3_SHIFT
        ) {
            return self.sync_xkb(xkb_h);
        }

        if base_ks == XK_ESCAPE && self.cancel_busy() {
            return true;
        }
        if matches!(
            self.model.state,
            ViewState::Busy | ViewState::Welcome | ViewState::Bye
        ) || self.starting
        {
            return false;
        }

        let effective_caps = caps_mod || self.model.caps;
        let level3 = xkb_h.is_some_and(|xh| u16::from(state) & xh.level3_mask() != 0);
        let char_ks = xkb_h
            .map(|xh| {
                let mods = u16::from(state);
                xh.keysym_for(keycode, self.model.layout_index, mods, shift, effective_caps, level3)
            })
            .filter(|&k| k != 0)
            .unwrap_or_else(|| pkeys.shifted_keysym(keycode, shift || effective_caps));
        let typed = xkb::keysym_to_char(char_ks);
        let ctrl_only = ctrl && !alt;
        // A keypad key acts as what XKB resolved it to: the decimal key types '.' while NumLock
        // is on and deletes (KP_Delete) while it is off.
        let key_ks = if xkb::is_keypad_keysym(base_ks) && xkb::is_keypad_keysym(char_ks) {
            char_ks
        } else {
            base_ks
        };

        if self.model.state == ViewState::Lock {
            self.lift(false);
            if let Some(ch) = typed {
                if !ch.is_control() && ch != ' ' && !ctrl_only {
                    self.type_char(ch);
                }
            }
            return true;
        }

        self.touch();

        if self.model.open_menu == OpenMenu::Language {
            match key_ks {
                XK_ESCAPE => {
                    self.model.open_menu = OpenMenu::None;
                    self.model.lang_filter.clear();
                    self.model.lang_scroll = 0;
                    self.model.lang_highlight = 0;
                    return true;
                }
                XK_UP => {
                    self.model.move_lang_highlight(-1);
                    return true;
                }
                XK_DOWN => {
                    self.model.move_lang_highlight(1);
                    return true;
                }
                XK_PAGE_UP => {
                    let step = self.model.max_lang_visible_rows() as isize;
                    self.model.move_lang_highlight(-step);
                    return true;
                }
                XK_PAGE_DOWN => {
                    let step = self.model.max_lang_visible_rows() as isize;
                    self.model.move_lang_highlight(step);
                    return true;
                }
                XK_RETURN | XK_KP_ENTER => {
                    let filtered = self.model.filtered_locales();
                    if let Some(meta) = filtered
                        .get(self.model.lang_highlight)
                        .or_else(|| filtered.first())
                        .copied()
                    {
                        self.select_locale(meta.code);
                    } else {
                        self.model.open_menu = OpenMenu::None;
                    }
                    return true;
                }
                XK_BACKSPACE => {
                    self.model.lang_filter.pop();
                    self.model.lang_scroll = 0;
                    self.model.lang_highlight = 0;
                    return true;
                }
                _ if !ctrl_only && !alt => {
                    if let Some(ch) = typed {
                        if !ch.is_control() && self.model.lang_filter.chars().count() < 32 {
                            self.model.lang_filter.push(ch);
                            self.model.lang_scroll = 0;
                            self.model.lang_highlight = 0;
                            return true;
                        }
                    }
                    return false;
                }
                _ => return false,
            }
        }

        if self.model.open_menu != OpenMenu::None {
            if base_ks == XK_ESCAPE {
                self.model.open_menu = OpenMenu::None;
                return true;
            }
            self.model.open_menu = OpenMenu::None;
        }

        if matches!(self.model.state, ViewState::Wrong | ViewState::Notice) {
            if matches!(key_ks, XK_RETURN | XK_KP_ENTER | XK_ESCAPE | XK_SPACE) {
                self.ok();
                return true;
            }
            return false;
        }

        match key_ks {
            XK_ESCAPE => {
                self.back_to_clock();
                true
            }
            XK_RETURN | XK_KP_ENTER => {
                self.submit();
                true
            }
            XK_BACKSPACE => {
                if ctrl_only {
                    self.clear_input();
                } else {
                    self.backspace();
                }
                true
            }
            XK_DELETE | XK_KP_DELETE => {
                // The caret always sits at the end, so Delete only removes a selection.
                if std::mem::take(&mut self.model.select_all) {
                    self.clear_input();
                }
                true
            }
            0x0075 | 0x0055 if ctrl_only => {
                // Ctrl+U clears password
                self.clear_input();
                true
            }
            0x0061 | 0x0041 if ctrl_only => {
                self.select_all();
                true
            }
            _ if ctrl_only => false,
            _ => {
                if let Some(ch) = typed {
                    self.type_char(ch);
                    true
                } else {
                    // Arrows / Home / End etc. drop a Ctrl+A selection like any text box.
                    std::mem::take(&mut self.model.select_all)
                }
            }
        }
    }

    fn on_key_release(&mut self, keycode: u8, pkeys: &PhysicalKeys, xkb_h: Option<&XkbHandle>) -> bool {
        let base_ks = pkeys.group0_keysym(keycode);
        let mut dirty = false;
        if self.chord.on_release(base_ks) {
            self.next_layout(xkb_h);
            dirty = true;
        }
        if self.sync_xkb(xkb_h) {
            dirty = true;
        }
        dirty
    }

    fn select_locale(&mut self, code: &str) {
        let Some(meta) = i18n::try_resolve_locale(code) else {
            return;
        };
        let prev_locale = self.model.locale_code.clone();
        self.model.locale_code = meta.code.to_string();
        let _ = i18n::set_active_locale(meta.code);
        self.model.open_menu = OpenMenu::None;
        self.model.lang_filter.clear();
        self.model.lang_scroll = 0;
        self.model.lang_highlight = 0;
        if self.waiting_prompt
            || self.model.prompt == phrase_for(&prev_locale, GreeterPhrase::Password)
            || self.model.prompt == phrase_for(&prev_locale, GreeterPhrase::UserName)
        {
            self.model.prompt = if self.model.secret {
                phrase_for(meta.code, GreeterPhrase::Password).to_string()
            } else {
                phrase_for(meta.code, GreeterPhrase::UserName).to_string()
            };
        }
        let _ = conf::persist_locale_safe(meta.code, self.preview_mode);
    }

    fn activate(&mut self, name: &str, xkb_h: Option<&XkbHandle>) {
        if matches!(
            self.model.state,
            ViewState::Busy | ViewState::Welcome | ViewState::Bye
        ) {
            return;
        }
        let is_menu_btn = matches!(name, "power" | "layout" | "lang" | "session" | "a11y")
            || name.starts_with("menu")
            || name.starts_with("lmenu")
            || name.starts_with("lang:")
            || name.starts_with("langmenu")
            || name.starts_with("smenu")
            || name.starts_with("amenu");
        if !is_menu_btn {
            self.model.open_menu = OpenMenu::None;
            self.model.lang_filter.clear();
        }
        if name != "eye" {
            self.model.select_all = false;
        }

        match name {
            "arrow" if self.model.state == ViewState::Signin => self.submit(),
            "eye" if self.model.state == ViewState::Signin => self.toggle_reveal(),
            "ok" if matches!(self.model.state, ViewState::Wrong | ViewState::Notice) => self.ok(),
            "power" => {
                self.model.open_menu = if self.model.open_menu == OpenMenu::Power {
                    OpenMenu::None
                } else {
                    OpenMenu::Power
                };
            }
            "layout" => {
                if self.model.layout_codes.len() > 1 {
                    self.model.open_menu = if self.model.open_menu == OpenMenu::Layout {
                        OpenMenu::None
                    } else {
                        OpenMenu::Layout
                    };
                }
            }
            "lang" => {
                if self.model.open_menu == OpenMenu::Language {
                    self.model.open_menu = OpenMenu::None;
                    self.model.lang_filter.clear();
                } else {
                    self.model.lang_filter.clear();
                    let cur_idx = i18n::LOCALES
                        .iter()
                        .position(|m| m.code == self.model.locale_code)
                        .unwrap_or(0);
                    let vis = self.model.max_lang_visible_rows();
                    self.model.lang_highlight = cur_idx;
                    self.model.lang_scroll = cur_idx.saturating_sub(vis / 2);
                    self.model.open_menu = OpenMenu::Language;
                }
            }
            "langmenu_up" => {
                self.model.scroll_lang(-3);
            }
            "langmenu_down" => {
                self.model.scroll_lang(3);
            }
            s if s.starts_with("lang:") => {
                self.select_locale(&s[5..]);
            }
            "session" => {
                if !self.model.sessions.is_empty() {
                    self.model.open_menu = if self.model.open_menu == OpenMenu::Session {
                        OpenMenu::None
                    } else {
                        OpenMenu::Session
                    };
                }
            }
            "a11y" => {
                self.model.open_menu = if self.model.open_menu == OpenMenu::Accessibility {
                    OpenMenu::None
                } else {
                    OpenMenu::Accessibility
                };
            }
            s if s.starts_with("menu:") => {
                self.model.open_menu = OpenMenu::None;
                let label = &s[5..];
                if let Some(act) = self
                    .model
                    .power_items
                    .iter()
                    .copied()
                    .find(|a| a.label() == label)
                {
                    self.do_power(act);
                }
            }
            s if s.starts_with("lmenu:") => {
                self.model.open_menu = OpenMenu::None;
                if let Ok(idx) = s[6..].parse::<usize>() {
                    self.set_layout(idx, xkb_h);
                }
            }
            s if s.starts_with("smenu:") => {
                self.model.open_menu = OpenMenu::None;
                if let Ok(idx) = s[6..].parse::<usize>() {
                    if idx < self.model.sessions.len() {
                        self.model.session_index = idx;
                    }
                }
            }
            "amenu:high_contrast" => {
                self.model.high_contrast = !self.model.high_contrast;
            }
            "amenu:large_text" => {
                self.model.large_text = !self.model.large_text;
            }
            "amenu:smooth_text" => {
                self.model.cfg.smooth_text = !self.model.cfg.smooth_text;
            }
            s if s.starts_with("user:") => {
                let idx = if s == "user:other" {
                    Some(-1)
                } else {
                    s[5..]
                        .parse::<i32>()
                        .ok()
                        .filter(|&i| i >= 0 && (i as usize) < self.model.users.len())
                };
                let Some(idx) = idx else {
                    return;
                };
                if idx != self.model.sel || self.model.state != ViewState::Signin {
                    self.model.sel = idx;
                    self.model.state = ViewState::Signin;
                    self.start_auth();
                }
            }
            _ => {}
        }
    }

    fn dump_state(&mut self, force: bool) {
        let Some(ref path) = self.ui_state_path else {
            return;
        };
        let rects_json: serde_json::Map<String, serde_json::Value> = self
            .model
            .rects
            .iter()
            .map(|(k, r)| (k.clone(), json!([r.x, r.y, r.w, r.h])))
            .collect();
        let val = json!({
            "pid": std::process::id(),
            "state": self.model.state.as_str(),
            "slide": (self.model.slide * 100.0).round() / 100.0,
            "dots": self.model.dots,
            "revealed": self.model.revealed_text.is_some(),
            "select_all": self.model.select_all,
            "text": if self.model.secret { "" } else { &self.model.text },
            "prompt": self.model.prompt,
            "secret": self.model.secret,
            "message": self.model.message,
            "notice": self.model.notice,
            "layout": self.model.layout_label,
            "locale": self.model.locale_code,
            "caps": self.model.caps,
            "power_menu": self.model.open_menu == OpenMenu::Power,
            "layout_menu": self.model.open_menu == OpenMenu::Layout,
            "lang_menu": self.model.open_menu == OpenMenu::Language,
            "lang_count": self.model.filtered_locales().len(),
            "session_menu": self.model.open_menu == OpenMenu::Session,
            "a11y_menu": self.model.open_menu == OpenMenu::Accessibility,
            "high_contrast": self.model.high_contrast,
            "large_text": self.model.large_text,
            "smooth_text": self.model.cfg.smooth_text,
            "session": self.model.sessions.get(self.model.session_index).map(|s| s.key.as_str()).unwrap_or(""),
            "power_items": self.model.power_items.iter().map(|a| a.label()).collect::<Vec<_>>(),
            "users": self.model.users.iter().map(|u| u.name.as_str()).collect::<Vec<_>>(),
            "sel": self.model.sel,
            "manual": self.model.manual,
            "hover": self.model.hover,
            "scale": self.model.scale,
            "rects": rects_json,
        });
        let s = val.to_string();
        if force || s != self.last_state_json {
            self.last_state_json = s.clone();
            let tmp = path.with_extension("tmp");
            if fs::write(&tmp, &s).is_ok() {
                let _ = fs::rename(&tmp, path);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Demo presets (exact 1:1 with greeter.py::DEMOS + extra THANKSOS states)
// ---------------------------------------------------------------------------

fn apply_demo_preset(demo: &str, ctl: &mut Controller<MockBackend>) {
    let m = &mut ctl.model;
    // Standard 2-layout set in demos so Layout menu & switcher match Python 1:1
    m.layout_codes = vec!["us".to_string(), "ua".to_string()];
    m.layout_items = vec![
        ("ENG".to_string(), "English (US)".to_string()),
        ("УКР".to_string(), "Ukrainian".to_string()),
    ];
    m.layout_index = 0;
    m.layout_label = "ENG".to_string();
    m.power_items = vec![PowerAction::Shutdown, PowerAction::Restart];

    match demo {
        "clock" => {
            m.state = ViewState::Lock;
            m.slide = 0.0;
        }
        "signin" => {
            m.state = ViewState::Signin;
            m.slide = 1.0;
        }
        "typing" => {
            m.state = ViewState::Signin;
            m.slide = 1.0;
            for ch in "123456789".chars() {
                ctl.pw.push_char(ch);
            }
            ctl.model.dots = ctl.pw.len_chars();
            ctl.model.hover = Some("arrow".to_string());
        }
        "reveal" => {
            m.state = ViewState::Signin;
            m.slide = 1.0;
            for ch in "thanksos2026".chars() {
                ctl.pw.push_char(ch);
            }
            ctl.model.dots = ctl.pw.len_chars();
            ctl.model.revealed_text = Some("thanksos2026".to_string());
            ctl.model.hover = Some("eye".to_string());
        }
        "busy" => {
            m.state = ViewState::Busy;
            m.slide = 1.0;
            m.dots = 9;
        }
        "caps" => {
            m.state = ViewState::Signin;
            m.slide = 1.0;
            for ch in "ABC".chars() {
                ctl.pw.push_char(ch);
            }
            ctl.model.dots = 3;
            ctl.model.caps = true;
        }
        "wrong" => {
            m.state = ViewState::Wrong;
            m.slide = 1.0;
            m.hover = Some("ok".to_string());
        }
        "power" => {
            m.state = ViewState::Signin;
            m.slide = 1.0;
            m.power_items = vec![PowerAction::Sleep_or_Suspend(), PowerAction::Shutdown, PowerAction::Restart];
            m.open_menu = OpenMenu::Power;
            m.hover = Some("menu:Shut down".to_string());
        }
        "layout" => {
            m.state = ViewState::Signin;
            m.slide = 1.0;
            m.open_menu = OpenMenu::Layout;
            m.hover = Some("lmenu:1".to_string());
        }
        "language" => {
            m.state = ViewState::Signin;
            m.slide = 1.0;
            m.open_menu = OpenMenu::Language;
            m.hover = Some("lang:uk".to_string());
        }
        "layout-ua" => {
            m.state = ViewState::Signin;
            m.slide = 1.0;
            m.dots = 4;
            m.layout_index = 1;
            m.layout_label = "УКР".to_string();
        }
        "session" => {
            m.state = ViewState::Signin;
            m.slide = 1.0;
            m.open_menu = OpenMenu::Session;
            m.hover = Some("smenu:0".to_string());
        }
        "a11y" => {
            m.state = ViewState::Signin;
            m.slide = 1.0;
            m.open_menu = OpenMenu::Accessibility;
            m.hover = Some("amenu:high_contrast".to_string());
        }
        "users" => {
            m.state = ViewState::Signin;
            m.slide = 1.0;
            m.manual = true;
        }
        "other-user" => {
            m.state = ViewState::Signin;
            m.slide = 1.0;
            m.manual = true;
            m.sel = -1;
            m.prompt = "User name".to_string();
            m.secret = false;
            m.text = "maria".to_string();
        }
        "new-password" => {
            m.state = ViewState::Signin;
            m.slide = 1.0;
            m.prompt = "New password".to_string();
            m.message = "You are required to change your password immediately (administrator enforced).".to_string();
        }
        "notice" => {
            m.state = ViewState::Notice;
            m.slide = 1.0;
            m.notice = "Couldn't shut down.\nalex is still signed in to this PC.\nSign out of alex first, or shut down from its desktop.".to_string();
        }
        "welcome" => {
            m.state = ViewState::Welcome;
            m.slide = 1.0;
        }
        _ => {
            m.state = ViewState::Signin;
            m.slide = 1.0;
        }
    }
}

impl PowerAction {
    #[allow(non_snake_case)]
    fn Sleep_or_Suspend() -> Self {
        Self::Suspend
    }
}

// ---------------------------------------------------------------------------
// X11 Window + Event Loop runner
// ---------------------------------------------------------------------------

struct RunOpts {
    preview: bool,
    demo: Option<String>,
    shot: Option<PathBuf>,
    wallpaper: Option<PathBuf>,
    multi_user: bool,
    time_str: Option<String>,
    size_override: Option<(u32, u32)>,
    ui_state: Option<PathBuf>,
}

fn write_ready_marker(scale: f32) {
    if let Ok(p) = env::var("THANKSOS_GREETER_READY") {
        if !p.is_empty() {
            let _ = fs::write(format!("{p}.scale"), format!("{scale}\n"));
            let _ = fs::write(&p, format!("ready {}\n", std::process::id()));
        }
    }
}

fn set_frameless_fullscreen(conn: &RustConnection, win: Window) {
    // _MOTIF_WM_HINTS: flags = 2 (decorations), decorations = 0
    if let Ok(Ok(r)) = conn.intern_atom(false, b"_MOTIF_WM_HINTS").map(|c| c.reply()) {
        let hints: [u32; 5] = [2, 0, 0, 0, 0];
        let _ = conn.change_property32(PropMode::REPLACE, win, r.atom, r.atom, &hints);
    }
    if let (Ok(st_a), Ok(fs_a)) = (
        conn.intern_atom(false, b"_NET_WM_STATE").map(|c| c.reply()),
        conn.intern_atom(false, b"_NET_WM_STATE_FULLSCREEN").map(|c| c.reply()),
    ) {
        if let (Ok(st), Ok(fs)) = (st_a, fs_a) {
            let _ = conn.change_property32(PropMode::REPLACE, win, st.atom, AtomEnum::ATOM, &[fs.atom]);
        }
    }
}

struct SecondaryCurtain {
    output_idx: usize,
    output: ScreenOutput,
    win: Window,
    gc: Gcontext,
    presenter: BandPresenter,
    assets: GreeterAssets,
}

impl SecondaryCurtain {
    #[allow(clippy::too_many_arguments)]
    fn create(
        conn: &RustConnection,
        target: (Window, u8, u32),
        output_idx: usize,
        output: ScreenOutput,
        scale: f32,
        cfg: &GreeterConfig,
        gr_theme: &GreeterTheme,
        flags: (bool, bool),
    ) -> Result<Self, String> {
        let (root, depth, visual) = target;
        let (high_contrast, frameless) = flags;
        let win = conn.generate_id().map_err(|e| e.to_string())?;
        let gc = conn.generate_id().map_err(|e| e.to_string())?;
        let aux = CreateWindowAux::new()
            .background_pixmap(BackPixmap::NONE)
            .bit_gravity(Gravity::NORTH_WEST)
            .event_mask(
                EventMask::EXPOSURE
                    | EventMask::ENTER_WINDOW
                    | EventMask::POINTER_MOTION
                    | EventMask::BUTTON_PRESS
                    | EventMask::KEY_PRESS
                    | EventMask::KEY_RELEASE,
            );
        conn.create_window(
            depth,
            win,
            root,
            output.x as i16,
            output.y as i16,
            output.w.max(1) as u16,
            output.h.max(1) as u16,
            0,
            WindowClass::INPUT_OUTPUT,
            visual,
            &aux,
        )
        .map_err(|e| e.to_string())?;
        let _ = conn.create_gc(gc, win, &CreateGCAux::new());
        let _ = conn.change_property8(
            PropMode::REPLACE,
            win,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            b"THANKSOS Login Curtain",
        );
        let _ = conn.change_property8(
            PropMode::REPLACE,
            win,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            b"thanksos-greeter\0thanksos-greeter\0",
        );
        if frameless {
            set_frameless_fullscreen(conn, win);
        }
        let assets = GreeterAssets::build(output.w.max(1), output.h.max(1), scale, cfg, gr_theme);
        let mut presenter = BandPresenter::new(conn, win, depth, output.w.max(1), output.h.max(1))?;
        let _ = presenter.render_backdrop_only(conn, win, gc, &assets, high_contrast);
        let _ = conn.map_window(win);
        presenter.repaint_expose(conn, win, gc, (0, 0, output.w.max(1) as u16, output.h.max(1) as u16));
        Ok(Self {
            output_idx,
            output,
            win,
            gc,
            presenter,
            assets,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn move_to(
        &mut self,
        conn: &RustConnection,
        output_idx: usize,
        output: ScreenOutput,
        scale: f32,
        cfg: &GreeterConfig,
        gr_theme: &GreeterTheme,
        high_contrast: bool,
    ) {
        let size_changed = self.output.w != output.w || self.output.h != output.h;
        self.output_idx = output_idx;
        self.output = output;
        let _ = conn.configure_window(
            self.win,
            &ConfigureWindowAux::new()
                .x(self.output.x)
                .y(self.output.y)
                .width(self.output.w.max(1))
                .height(self.output.h.max(1))
                .stack_mode(StackMode::BELOW),
        );
        if size_changed {
            self.assets = GreeterAssets::build(self.output.w.max(1), self.output.h.max(1), scale, cfg, gr_theme);
            let _ = self
                .presenter
                .resize(conn, self.win, self.output.w.max(1), self.output.h.max(1));
        }
        let _ = self
            .presenter
            .render_backdrop_only(conn, self.win, self.gc, &self.assets, high_contrast);
        let _ = conn.flush();
    }

    fn release(mut self, conn: &RustConnection) {
        self.presenter.release(conn);
        let _ = conn.free_gc(self.gc);
        let _ = conn.destroy_window(self.win);
    }
}

/// Scale for a window on `target` (`None` = no RandR geometry known), clamped to `win_h`.
fn resolve_scale_for_outputs(
    cfg: &GreeterConfig,
    conn: &RustConnection,
    screen_num: usize,
    target: Option<&ScreenOutput>,
    win_h: u32,
) -> f32 {
    let mut s = if env::var_os("THANKSOS_SCALE_FACTOR").is_some()
        || env::var_os("THANKSOS_SCALE").is_some()
        || env::var_os("QT_SCREEN_SCALE_FACTORS").is_some()
    {
        detect_scale_strict(Some(conn), screen_num)
    } else {
        match cfg.scale {
            ScaleSetting::Fixed(v) => v,
            ScaleSetting::Auto => {
                match target {
                    Some(o) => xkb::fit_output(o),
                    None => detect_scale_strict(Some(conn), screen_num),
                }
            }
        }
    };
    if !s.is_finite() {
        s = 1.0;
    }
    // Ensure vertical fit (matching screens.py FIT_MIN_HEIGHT = 720)
    while s > 1.0 && (win_h as f32) / s < 720.0 {
        s -= 0.25;
    }
    s.clamp(1.0, 4.0)
}

/// Disable core dumps and same-UID ptrace/memory inspection when running as the real greeter.
fn harden_process_memory() {
    // SAFETY: `setrlimit(RLIMIT_CORE, {0, 0})` and `prctl(PR_SET_DUMPABLE, 0)` are process-wide
    // hardening syscalls with no pointer aliasing hazards.
    unsafe {
        let rl = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        let _ = libc::setrlimit(libc::RLIMIT_CORE, &rl);
        let _ = libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0);
    }
}

fn run_with_backend<B: GreeterBackend>(
    backend: B,
    mut cfg: GreeterConfig,
    opts: &RunOpts,
    setup_extra: impl FnOnce(&mut Controller<B>),
) -> i32 {
    let t0 = Instant::now();
    if !opts.preview && opts.demo.is_none() {
        harden_process_memory();
    }
    shm_surface::configure_glibc_allocator();
    let sig_pipe = signal_wake_pipe();
    if let Some((_, wfd)) = sig_pipe {
        SIG_WAKE_FD.store(wfd, Ordering::SeqCst);
    }
    unsafe {
        libc::signal(libc::SIGTERM, on_sig as *const () as usize as libc::sighandler_t);
        libc::signal(libc::SIGINT, on_sig as *const () as usize as libc::sighandler_t);
        libc::signal(libc::SIGHUP, on_sig as *const () as usize as libc::sighandler_t);
    }

    if let Some(ref wp) = opts.wallpaper {
        cfg.picture = wp.to_string_lossy().to_string();
    }

    let (conn, screen_num) = match RustConnection::connect(None) {
        Ok(c) => c,
        Err(e) => {
            log_msg(&format!("X11 connect failed: {e}"));
            return EXIT_FAIL;
        }
    };
    let screen = &conn.setup().roots[screen_num];
    let root = screen.root;
    let depth = screen.root_depth;
    let visual = screen.root_visual;

    let mut outs = xkb::query_outputs(&conn, screen_num);
    let mut active_idx = xkb::pick_primary_index(&outs).unwrap_or(0);
    let primary = outs.get(active_idx);
    let (scr_x, scr_y, scr_w, scr_h, scr_name) = match primary {
        Some(o) => (o.x, o.y, o.w, o.h, o.name.clone()),
        None => (
            0,
            0,
            screen.width_in_pixels as u32,
            screen.height_in_pixels as u32,
            "root".to_string(),
        ),
    };

    let (win_x, win_y, win_w, win_h, frameless) = if let Some((w, h)) = opts.size_override {
        (0, 0, w.max(640), h.max(400), false)
    } else {
        (scr_x, scr_y, scr_w, scr_h, true)
    };
    let scale = resolve_scale_for_outputs(&cfg, &conn, screen_num, primary, win_h);

    let mut xkb_h = XkbHandle::open();
    if let Some(ref mut xh) = xkb_h {
        xh.set_numlock_vmod(xkb::numlock_vmod_mask(&conn));
    }
    // NumLock on at start (`numlock=` in the greeter conf, default true), and again for a
    // keyboard attached to the core keyboard below (it starts with NumLock off). Keymap
    // reloads, switching between attached keyboards and layout switches keep the lock state,
    // so a NumLock the user turned off stays off.
    let want_numlock = cfg.numlock && !opts.preview && opts.demo.is_none();
    if want_numlock {
        if let Some(ref xh) = xkb_h {
            if !xh.enable_numlock() {
                log_msg("numlock: XkbLockModifiers failed");
            }
        }
    }

    let mut pkeys = PhysicalKeys::from_connection(&conn);
    let mut text = match TextEngine::new(None) {
        Some(t) => t,
        None => {
            log_msg("TextEngine init failed (libfreetype/libfontconfig unavailable)");
            return EXIT_FAIL;
        }
    };
    text.set_mode(if cfg.smooth_text {
        TextMode::Smooth
    } else {
        TextMode::HardPixel
    });

    let mut model = GreeterModel::new(win_w, win_h, scale, cfg.clone());
    model.locale_code = conf::load_initial_locale();
    let _ = i18n::set_active_locale(&model.locale_code);
    model.prompt = phrase_for(&model.locale_code, GreeterPhrase::Password).to_string();
    model.net_up = conf::network_up();
    if let Some(ref ts) = opts.time_str {
        model.fixed_time = render::parse_fixed_time(ts);
    }

    // Read XKB layouts from root window
    let codes = xkb::read_layouts(&conn, root);
    let descs = xkb::layout_descriptions_for(&codes);
    model.layout_items = codes
        .iter()
        .map(|c| {
            let short = xkb::layout_label(c);
            let long = descs.get(c).cloned().unwrap_or_else(|| c.clone());
            (short, long)
        })
        .collect();
    model.layout_codes = codes;
    if !model.layout_codes.is_empty() {
        model.layout_label = xkb::layout_label(&model.layout_codes[0]);
    }

    let mut ctl = Controller::new(backend, model, opts.preview, opts.ui_state.clone());
    if let Err(e) = ctl.init_backend() {
        log_msg(&format!("backend connect failed: {e}"));
        return EXIT_FAIL;
    }
    if !opts.preview && opts.demo.is_none() {
        ctl.sync_xkb(xkb_h.as_ref());
    }
    setup_extra(&mut ctl);

    // Build compact cached background layers (< 3 MB total RAM!)
    let mut assets = GreeterAssets::build(win_w, win_h, scale, &ctl.model.cfg, &ctl.model.theme);

    let win = match conn.generate_id() {
        Ok(id) => id,
        Err(e) => {
            log_msg(&format!("generate_id: {e}"));
            return EXIT_FAIL;
        }
    };
    let gc = match conn.generate_id() {
        Ok(id) => id,
        Err(e) => {
            log_msg(&format!("generate_id gc: {e}"));
            return EXIT_FAIL;
        }
    };

    // Zero-flicker window creation: BackPixmap::NONE prevents X11 background clears!
    let aux = CreateWindowAux::new()
        .background_pixmap(BackPixmap::NONE)
        .bit_gravity(Gravity::NORTH_WEST)
        .event_mask(
            EventMask::EXPOSURE
                | EventMask::KEY_PRESS
                | EventMask::KEY_RELEASE
                | EventMask::BUTTON_PRESS
                | EventMask::BUTTON_RELEASE
                | EventMask::POINTER_MOTION
                | EventMask::STRUCTURE_NOTIFY,
        );
    if let Err(e) = conn.create_window(
        depth,
        win,
        root,
        win_x as i16,
        win_y as i16,
        win_w as u16,
        win_h as u16,
        0,
        WindowClass::INPUT_OUTPUT,
        visual,
        &aux,
    ) {
        log_msg(&format!("create_window: {e}"));
        return EXIT_FAIL;
    }
    let _ = conn.create_gc(gc, win, &CreateGCAux::new());
    let _ = conn.change_property8(
        PropMode::REPLACE,
        win,
        AtomEnum::WM_NAME,
        AtomEnum::STRING,
        b"THANKSOS Login Screen",
    );
    let _ = conn.change_property8(
        PropMode::REPLACE,
        win,
        AtomEnum::WM_CLASS,
        AtomEnum::STRING,
        b"thanksos-greeter\0thanksos-greeter\0",
    );
    if frameless {
        set_frameless_fullscreen(&conn, win);
    }

    let wm_protocols = conn
        .intern_atom(false, b"WM_PROTOCOLS")
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| r.atom)
        .unwrap_or(0);
    let wm_delete = conn
        .intern_atom(false, b"WM_DELETE_WINDOW")
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| r.atom)
        .unwrap_or(0);
    if wm_protocols != 0 && wm_delete != 0 {
        let _ = conn.change_property32(
            PropMode::REPLACE,
            win,
            wm_protocols,
            AtomEnum::ATOM,
            &[wm_delete],
        );
    }

    apply_cursor_env(&ctl.model.cfg, scale);
    let mut cursors = CursorManager::new(&conn, screen_num, scale);
    let live_screen = !opts.preview && opts.size_override.is_none();
    if live_screen {
        // A bare greeter X server would otherwise show its built-in "X" until the first motion.
        cursors.set_root_arrow(&conn);
    }
    let mut presenter = match BandPresenter::new(&conn, win, depth, win_w, win_h) {
        Ok(p) => p,
        Err(e) => {
            log_msg(&format!("BandPresenter init failed: {e}"));
            return EXIT_FAIL;
        }
    };

    // Create backdrop curtain windows for every non-primary connected RandR output so secondary
    // monitors never expose raw unpainted X11 root pixels.
    let mut curtains: Vec<SecondaryCurtain> = Vec::new();
    if opts.size_override.is_none() && outs.len() > 1 {
        for (idx, out) in xkb::secondary_outputs(&outs, active_idx) {
            let c_scale = resolve_scale_for_outputs(&ctl.model.cfg, &conn, screen_num, Some(&out), out.h);
            match SecondaryCurtain::create(
                &conn,
                (root, depth, visual),
                idx,
                out,
                c_scale,
                &ctl.model.cfg,
                &ctl.model.theme,
                (ctl.model.high_contrast, frameless),
            ) {
                Ok(c) => curtains.push(c),
                Err(e) => log_msg(&format!("secondary curtain init failed: {e}")),
            }
        }
    }

    // Paint initial frame into offscreen Pixmap BEFORE mapping -> ZERO flash!
    if let Err(e) = presenter.render_and_present(&conn, win, gc, &mut text, &mut ctl.model, &mut assets) {
        for c in curtains {
            c.release(&conn);
        }
        log_msg(&format!("initial paint failed: {e}"));
        return EXIT_FAIL;
    }
    let _ = conn.map_window(win);
    let _ = conn.configure_window(win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
    presenter.repaint_expose(&conn, win, gc, (0, 0, win_w as u16, win_h as u16));
    let _ = conn.sync();
    shm_surface::trim_heap();

    let open_ms = (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
    if !opts.preview && opts.demo.is_none() {
        write_ready_marker(scale);
        let nl = xkb_h.as_ref().and_then(|xh| xh.numlock_on()).unwrap_or(false);
        let nl_mask = xkb_h.as_ref().map_or_else(String::new, |xh| {
            let from = if xh.numlock_from_vmod() { "NumLock vmod" } else { "fallback" };
            format!(" (mask 0x{:02x} from {from})", xh.numlock_mask())
        });
        log_msg(&format!(
            "ready in {open_ms:.1} ms (screen {scr_name} {win_w}x{win_h}, scale {scale}, outputs {}, numlock {nl}{nl_mask}, layouts {})",
            outs.len(),
            ctl.model.layout_codes.join(",")
        ));
    }
    ctl.dump_state(true);

    // One-shot PNG capture (`--shot FILE`)
    if let Some(ref sp) = opts.shot {
        let res = presenter.save_png_banded(sp, &mut text, &mut ctl.model, &mut assets);
        for c in curtains {
            c.release(&conn);
        }
        cursors.release(&conn);
        presenter.release(&conn);
        let _ = conn.free_gc(gc);
        let _ = conn.destroy_window(win);
        let _ = conn.flush();
        match res {
            Ok(()) => {
                println!(
                    "{}",
                    json!({
                        "open_ms": open_ms,
                        "width": win_w,
                        "height": win_h,
                        "scale": scale,
                        "state": ctl.model.state.as_str(),
                        "shot": sp,
                    })
                );
                return EXIT_OK;
            }
            Err(e) => {
                log_msg(&format!("save_png failed: {e}"));
                return EXIT_FAIL;
            }
        }
    }

    // Helper closure to re-anchor the active login UI to `new_idx` and swap the displaced curtain
    // back onto the previous active monitor so every connected output stays painted.
    let mut prev_high_contrast = ctl.model.high_contrast;

    // Main zero-flicker event loop (X11 + GLib pump + OutCubic slide animation + minute clock)
    let xfd = conn.stream().as_raw_fd();
    // Caps Lock / layout changes arrive as XKB StateNotify; poll XkbGetState only without them.
    let xkb_events = if opts.preview { None } else { xkb::enable_xkb_state_events(&conn) };
    // XI2 HierarchyChanged: a keyboard attached to the core keyboard gets NumLock locked on.
    let core_kbd = if want_numlock { xkb::watch_keyboard_attach(&conn, root) } else { None };
    let mut last_minute = current_minute_key();
    let mut last_kbd_poll = Instant::now();
    let mut running = true;
    // Set when the X server connection is gone: the greeter wipes its secrets and exits.
    let mut x_dead = false;
    // An event x11rb buffered while waiting for a reply: `poll()` on the socket can't see it.
    let mut carried_event: Option<Event> = None;
    // Monitor hot-plug / mode changes (a 4K panel waking from DPMS after the greeter started).
    if live_screen {
        use x11rb::protocol::randr::{ConnectionExt as _, NotifyMask};
        let _ = conn.randr_select_input(
            root,
            NotifyMask::SCREEN_CHANGE | NotifyMask::CRTC_CHANGE | NotifyMask::OUTPUT_CHANGE,
        );
    }

    while running && !x_dead && !STOP.load(Ordering::SeqCst) {
        let mut need_redraw = false;
        let mut last_motion: Option<(i32, i32)> = None;
        let mut switch_output: Option<usize> = None;
        let mut xkb_state_changed = false;
        // A keymap change arrived: both key maps are re-read before the next key event.
        let mut keymap_stale = false;
        let mut keyboard_attached = false;
        let mut outputs_changed = false;
        // Typing that only changed the input row (dots / text / caret / selection).
        let mut input_dirty = false;

        loop {
            let ev = match carried_event.take() {
                Some(ev) => ev,
                None => match conn.poll_for_event() {
                    Ok(Some(ev)) => ev,
                    Ok(None) => break,
                    Err(e) => {
                        log_msg(&format!("X server connection lost: {e}"));
                        x_dead = true;
                        break;
                    }
                },
            };
            match ev {
                Event::RandrScreenChangeNotify(_) | Event::RandrNotify(_) => {
                    outputs_changed = true;
                }
                Event::Expose(ex) => {
                    if ex.window == win {
                        // Instant 0.05ms VRAM repaint from back_pix (zero re-render, zero flicker)
                        presenter.repaint_expose(
                            &conn,
                            win,
                            gc,
                            (ex.x as i16, ex.y as i16, ex.width, ex.height),
                        );
                    } else if let Some(curtain) = curtains.iter().find(|c| c.win == ex.window) {
                        curtain.presenter.repaint_expose(
                            &conn,
                            curtain.win,
                            curtain.gc,
                            (ex.x as i16, ex.y as i16, ex.width, ex.height),
                        );
                    }
                }
                Event::ClientMessage(cm) => {
                    if cm.type_ == wm_protocols && cm.data.as_data32()[0] == wm_delete {
                        running = false;
                    }
                }
                Event::EnterNotify(en) => {
                    if opts.size_override.is_none() && outs.len() > 1 {
                        if let Some(c) = curtains.iter().find(|c| c.win == en.event) {
                            if c.output_idx != active_idx {
                                switch_output = Some(c.output_idx);
                            }
                        }
                    }
                }
                Event::MotionNotify(mn) => {
                    // Moving the mouse is activity: it holds off the idle return to the clock.
                    ctl.touch();
                    if mn.event == win {
                        // Coalesce high-rate mouse motion bursts
                        last_motion = Some((mn.event_x as i32, mn.event_y as i32));
                    } else if opts.size_override.is_none() && outs.len() > 1 {
                        if let Some(c) = curtains.iter().find(|c| c.win == mn.event) {
                            if c.output_idx != active_idx {
                                switch_output = Some(c.output_idx);
                            }
                        }
                    }
                }
                Event::ButtonPress(bp) => {
                    if bp.event != win {
                        if let Some(c) = curtains.iter().find(|c| c.win == bp.event) {
                            switch_output = Some(c.output_idx);
                        }
                        if bp.detail == 1 || bp.detail == 4 || bp.detail == 5 {
                            ctl.cancel_autologin();
                            if ctl.model.state == ViewState::Lock {
                                ctl.lift(false);
                                need_redraw = true;
                            }
                        }
                        continue;
                    }
                    if bp.detail == 4 || bp.detail == 5 {
                        ctl.cancel_autologin();
                        if ctl.model.state == ViewState::Lock {
                            ctl.lift(false);
                            need_redraw = true;
                        } else if ctl.model.open_menu == OpenMenu::Language {
                            ctl.model.scroll_lang(if bp.detail == 4 { -2 } else { 2 });
                            need_redraw = true;
                        }
                    } else if bp.detail == 1 {
                        ctl.cancel_autologin();
                        if ctl.model.state == ViewState::Lock {
                            ctl.lift(false);
                            need_redraw = true;
                        } else {
                            ctl.touch();
                            let (bx, by) = (bp.event_x as i32, bp.event_y as i32);
                            if ctl.model.open_menu == OpenMenu::Language && ctl.model.lang_sb_press(bx, by) {
                                ctl.model.pressed = None;
                                need_redraw = true;
                            } else {
                                let h = ctl.model.hit(bx, by);
                                if ctl.model.pressed != h {
                                    ctl.model.pressed = h;
                                    need_redraw = true;
                                }
                            }
                        }
                    }
                }
                Event::ButtonRelease(br) => {
                    if br.event == win && br.detail == 1 && ctl.model.state != ViewState::Lock {
                        if ctl.model.lang_sb_release() {
                            need_redraw = true;
                            continue;
                        }
                        let h = ctl.model.hit(br.event_x as i32, br.event_y as i32);
                        let pressed = ctl.model.pressed.take();
                        if let (Some(p), Some(hit_name)) = (pressed, h.as_deref()) {
                            if p == hit_name {
                                ctl.activate(hit_name, xkb_h.as_ref());
                            }
                        } else if ctl.model.open_menu != OpenMenu::None && h.is_none() {
                            ctl.model.open_menu = OpenMenu::None;
                        }
                        need_redraw = true;
                    }
                }
                Event::KeyPress(kp) => {
                    if std::mem::take(&mut keymap_stale) {
                        refresh_keymaps(&conn, &mut pkeys, &mut xkb_h);
                    }
                    let before = ctl.model.layout_signature();
                    if ctl.on_key_press(kp.detail, kp.state, &pkeys, xkb_h.as_ref()) {
                        if ctl.model.layout_signature() == before {
                            input_dirty = true;
                        } else {
                            need_redraw = true;
                        }
                    }
                }
                Event::KeyRelease(kr) => {
                    if std::mem::take(&mut keymap_stale) {
                        refresh_keymaps(&conn, &mut pkeys, &mut xkb_h);
                    }
                    if ctl.on_key_release(kr.detail, &pkeys, xkb_h.as_ref()) {
                        need_redraw = true;
                    }
                }
                Event::Unknown(ref raw)
                    if xkb_events.is_some_and(|first| xkb::is_xkb_state_notify(raw, first)) =>
                {
                    xkb_state_changed = true;
                }
                Event::Unknown(ref raw)
                    if xkb_events.is_some_and(|first| {
                        thanksos_common_rs::xkb::is_xkb_keymap_change(raw, first)
                    }) =>
                {
                    keymap_stale = true;
                    xkb_state_changed = true;
                }
                // x11rb parses XKB events itself once its `xkb` feature is on.
                Event::XkbStateNotify(_) if xkb_events.is_some() => {
                    xkb_state_changed = true;
                }
                Event::XkbMapNotify(_) | Event::XkbNewKeyboardNotify(_) if xkb_events.is_some() => {
                    keymap_stale = true;
                    xkb_state_changed = true;
                }
                Event::XinputHierarchy(ref h)
                    if core_kbd.is_some_and(|kbd| xkb::is_keyboard_attach(h, kbd)) =>
                {
                    keyboard_attached = true;
                }
                _ => {}
            }
        }

        if x_dead {
            break;
        }

        // Outputs were added, removed or re-moded: rebuild every window for the new layout.
        if outputs_changed && live_screen {
            let fresh = xkb::query_outputs(&conn, screen_num);
            if fresh != outs {
                let keep_name = outs.get(active_idx).map(|o| o.name.clone());
                let new_active = keep_name
                    .and_then(|n| fresh.iter().position(|o| o.name == n))
                    .or_else(|| xkb::pick_primary_index(&fresh))
                    .unwrap_or(0);
                for c in curtains.drain(..) {
                    c.release(&conn);
                }
                outs = fresh;
                active_idx = new_active.min(outs.len().saturating_sub(1));
                if let Some(target) = outs.get(active_idx).cloned() {
                    let new_scale = resolve_scale_for_outputs(
                        &ctl.model.cfg,
                        &conn,
                        screen_num,
                        Some(&target),
                        target.h,
                    );
                    let (tw, th) = (target.w.max(1), target.h.max(1));
                    let size_changed = ctl.model.width != tw || ctl.model.height != th;
                    let scale_changed = (ctl.model.scale - new_scale).abs() > f32::EPSILON;
                    ctl.model.width = tw;
                    ctl.model.height = th;
                    ctl.model.scale = new_scale;
                    ctl.model.open_menu = OpenMenu::None;
                    ctl.model.hover = None;
                    ctl.model.pressed = None;
                    let _ = conn.configure_window(
                        win,
                        &ConfigureWindowAux::new()
                            .x(target.x)
                            .y(target.y)
                            .width(tw)
                            .height(th)
                            .stack_mode(StackMode::ABOVE),
                    );
                    if size_changed || scale_changed {
                        assets =
                            GreeterAssets::build(tw, th, new_scale, &ctl.model.cfg, &ctl.model.theme);
                        let _ = presenter.resize(&conn, win, tw, th);
                    }
                    if scale_changed {
                        cursors.release(&conn);
                        apply_cursor_env(&ctl.model.cfg, new_scale);
                        cursors = CursorManager::new(&conn, screen_num, new_scale);
                        cursors.set_root_arrow(&conn);
                    }
                }
                if outs.len() > 1 {
                    for (idx, out) in xkb::secondary_outputs(&outs, active_idx) {
                        let c_scale = resolve_scale_for_outputs(
                            &ctl.model.cfg,
                            &conn,
                            screen_num,
                            Some(&out),
                            out.h,
                        );
                        match SecondaryCurtain::create(
                            &conn,
                            (root, depth, visual),
                            idx,
                            out,
                            c_scale,
                            &ctl.model.cfg,
                            &ctl.model.theme,
                            (ctl.model.high_contrast, frameless),
                        ) {
                            Ok(c) => curtains.push(c),
                            Err(e) => log_msg(&format!("secondary curtain init failed: {e}")),
                        }
                    }
                }
                let _ = conn.set_input_focus(InputFocus::POINTER_ROOT, win, x11rb::CURRENT_TIME);
                switch_output = None;
                need_redraw = true;
            }
        }

        // Re-anchor active login UI onto the monitor under the pointer
        if let Some(new_idx) = switch_output {
            if new_idx != active_idx && new_idx < outs.len() {
                let old_idx = active_idx;
                let target = outs[new_idx].clone();
                let old_out = outs[old_idx].clone();
                active_idx = new_idx;
                let size_changed = ctl.model.width != target.w || ctl.model.height != target.h;
                let new_scale =
                    resolve_scale_for_outputs(&ctl.model.cfg, &conn, screen_num, Some(&target), target.h);
                ctl.model.width = target.w.max(1);
                ctl.model.height = target.h.max(1);
                ctl.model.scale = new_scale;
                ctl.model.open_menu = OpenMenu::None;
                ctl.model.hover = None;
                ctl.model.pressed = None;

                let _ = conn.configure_window(
                    win,
                    &ConfigureWindowAux::new()
                        .x(target.x)
                        .y(target.y)
                        .width(target.w.max(1))
                        .height(target.h.max(1))
                        .stack_mode(StackMode::ABOVE),
                );
                if size_changed {
                    assets = GreeterAssets::build(
                        target.w.max(1),
                        target.h.max(1),
                        new_scale,
                        &ctl.model.cfg,
                        &ctl.model.theme,
                    );
                    let _ = presenter.resize(&conn, win, target.w.max(1), target.h.max(1));
                }
                if let Some(curtain) = curtains.iter_mut().find(|c| c.output_idx == new_idx) {
                    let old_scale = resolve_scale_for_outputs(
                        &ctl.model.cfg,
                        &conn,
                        screen_num,
                        Some(&old_out),
                        old_out.h,
                    );
                    curtain.move_to(
                        &conn,
                        old_idx,
                        old_out,
                        old_scale,
                        &ctl.model.cfg,
                        &ctl.model.theme,
                        ctl.model.high_contrast,
                    );
                }
                let _ = conn.set_input_focus(InputFocus::POINTER_ROOT, win, x11rb::CURRENT_TIME);
                need_redraw = true;
            }
        }

        // Keep secondary curtains in sync if high-contrast accessibility mode is toggled
        if ctl.model.high_contrast != prev_high_contrast {
            prev_high_contrast = ctl.model.high_contrast;
            for c in &mut curtains {
                let _ = c.presenter.render_backdrop_only(
                    &conn,
                    c.win,
                    c.gc,
                    &c.assets,
                    prev_high_contrast,
                );
            }
        }

        // Process coalesced pointer motion + HiDPI CursorManager
        if let Some((mx, my)) = last_motion {
            if ctl.model.slide > 0.0 {
                if ctl.model.lang_sb_drag.is_some() {
                    if ctl.model.lang_sb_drag(my) {
                        need_redraw = true;
                    }
                    cursors.set(&conn, win, CursorKind::Pointer);
                } else {
                    let h = ctl.model.hit(mx, my);
                    if h != ctl.model.hover {
                        ctl.model.hover = h.clone();
                        need_redraw = true;
                    }
                    let kind = if ctl.model.in_text_field(mx, my) {
                        CursorKind::Text
                    } else if h.is_some()
                        && !matches!(
                            h.as_deref(),
                            Some("menu" | "lmenu" | "langmenu" | "smenu" | "amenu")
                        )
                    {
                        CursorKind::Pointer
                    } else {
                        CursorKind::Arrow
                    };
                    cursors.set(&conn, win, kind);
                }
            } else {
                cursors.set(&conn, win, CursorKind::Arrow);
            }
        }

        // Pump LightDM / MockBackend events
        if ctl.pump_backend() {
            need_redraw = true;
        }
        if ctl.should_exit_ok {
            break;
        }
        if ctl.disconnected || ctl.backend.disconnected() {
            ctl.disconnected = true;
            break;
        }
        if ctl.busy_watchdog() {
            need_redraw = true;
        }

        // Step slide animation (~120 Hz smooth curtain)
        if let Some(val) = ctl.anim.step() {
            ctl.model.slide = val;
            need_redraw = true;
        }

        // XKB / Caps Lock: event-driven (StateNotify), or a 250 ms XkbGetState poll as fallback
        let kbd_poll_due = xkb_events.is_none()
            && !opts.preview
            && last_kbd_poll.elapsed() >= Duration::from_millis(KBD_POLL_MS);
        if kbd_poll_due {
            last_kbd_poll = Instant::now();
        }
        if keymap_stale {
            refresh_keymaps(&conn, &mut pkeys, &mut xkb_h);
        }
        // A newly attached keyboard starts with NumLock off: lock it on like at start.
        if keyboard_attached {
            if let Some(ref xh) = xkb_h {
                if !xh.enable_numlock() {
                    log_msg("numlock: XkbLockModifiers failed after keyboard attach");
                }
            }
            xkb_state_changed = true;
        }
        if !opts.preview && (xkb_state_changed || kbd_poll_due) && ctl.sync_xkb(xkb_h.as_ref()) {
            need_redraw = true;
        }
        // Minute clock tick (also refreshes the network indicator)
        if ctl.model.fixed_time.is_none() {
            let mk = current_minute_key();
            if mk != last_minute {
                last_minute = mk;
                ctl.model.net_up = conf::network_up();
                need_redraw = true;
            }
        }
        // Idle return to the clock view
        if matches!(
            ctl.model.state,
            ViewState::Signin | ViewState::Wrong | ViewState::Notice
        ) && !opts.preview
        {
            let idle_s = Duration::from_secs(ctl.model.cfg.idle_seconds as u64);
            if ctl.last_activity.elapsed() >= idle_s {
                ctl.back_to_clock();
                need_redraw = true;
            }
        }

        // Typing only touches the input row: repaint that strip, not the whole frame.
        let strip = if !need_redraw && input_dirty {
            ctl.model.input_row_span()
        } else {
            None
        };
        if input_dirty && strip.is_none() {
            need_redraw = true;
        }
        if let (Some(rows), true) = (strip, running) {
            if let Err(e) = presenter.render_rows_and_present(
                &conn,
                win,
                gc,
                &mut text,
                &mut ctl.model,
                &mut assets,
                rows,
            ) {
                if conn.sync().is_err() {
                    log_msg(&format!("X server connection lost while painting: {e}"));
                    x_dead = true;
                    break;
                }
                log_msg(&format!("paint failed: {e}"));
            }
            ctl.dump_state(false);
        }
        if need_redraw && running {
            if let Err(e) = presenter.render_and_present(
                &conn,
                win,
                gc,
                &mut text,
                &mut ctl.model,
                &mut assets,
            ) {
                // A dead X server fails the round trip too; anything else is logged and retried.
                if conn.sync().is_err() {
                    log_msg(&format!("X server connection lost while painting: {e}"));
                    x_dead = true;
                    break;
                }
                log_msg(&format!("paint failed: {e}"));
            }
            ctl.dump_state(false);
        }

        if !running || STOP.load(Ordering::SeqCst) {
            break;
        }

        // Sleep until the X socket / a backend fd is readable or the next real deadline: zero
        // periodic wakeups while the login screen sits idle.
        let now = Instant::now();
        let mut deadlines: Vec<Instant> = Vec::with_capacity(4);
        if let Some(d) = ctl.next_deadline(!opts.preview) {
            deadlines.push(d);
        }
        if ctl.model.fixed_time.is_none() {
            deadlines.push(now + ms_until_next_minute());
        }
        if xkb_events.is_none() && !opts.preview {
            deadlines.push(last_kbd_poll + Duration::from_millis(KBD_POLL_MS));
        }
        if let Err(e) = conn.flush() {
            log_msg(&format!("X server connection lost: {e}"));
            x_dead = true;
            break;
        }
        carried_event = match conn.poll_for_event() {
            Ok(ev) => ev,
            Err(e) => {
                log_msg(&format!("X server connection lost: {e}"));
                x_dead = true;
                break;
            }
        };
        let mut timeout_ms = loop_timeout_ms(
            now,
            &deadlines,
            ctl.anim.active,
            ctl.backend.has_pending() || carried_event.is_some(),
        );

        let backend_poll = ctl.backend.poll_prepare();
        let mut pfds: Vec<libc::pollfd> = Vec::with_capacity(8);
        pfds.push(libc::pollfd {
            fd: xfd,
            events: libc::POLLIN,
            revents: 0,
        });
        if let Some((rfd, _)) = sig_pipe {
            pfds.push(libc::pollfd {
                fd: rfd,
                events: libc::POLLIN,
                revents: 0,
            });
        }
        let backend_start = pfds.len();
        let n_backend = match backend_poll {
            Some((fds, backend_timeout)) => {
                timeout_ms = merge_timeout(timeout_ms, backend_timeout);
                let n = fds.len();
                pfds.extend(fds);
                Some(n)
            }
            None => {
                // Backend can't expose its fds: bounded polling keeps it serviced.
                timeout_ms = merge_timeout(timeout_ms, FALLBACK_POLL_MS);
                None
            }
        };
        unsafe {
            libc::poll(pfds.as_mut_ptr(), pfds.len() as libc::nfds_t, timeout_ms);
        }
        // A hung-up X socket stays "ready" forever: treat it as a dead server, never spin.
        if (pfds[0].revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL)) != 0 {
            log_msg("X server socket hung up");
            x_dead = true;
            break;
        }
        if n_backend.is_some() {
            ctl.backend.poll_finish(&mut pfds[backend_start..]);
        }
    }

    ctl.wipe_secret();
    if let Some((rfd, wfd)) = sig_pipe {
        SIG_WAKE_FD.store(-1, Ordering::SeqCst);
        // SAFETY: both descriptors were created by `signal_wake_pipe` and are closed once.
        unsafe {
            libc::close(rfd);
            libc::close(wfd);
        }
    }
    if x_dead {
        // Nothing to release on a dead connection.
        return EXIT_FAIL;
    }
    for c in curtains {
        c.release(&conn);
    }
    cursors.release(&conn);
    presenter.release(&conn);
    let _ = conn.free_gc(gc);
    let _ = conn.destroy_window(win);
    let _ = conn.flush();

    if ctl.should_exit_ok {
        EXIT_OK
    } else if ctl.disconnected {
        EXIT_FAIL
    } else if STOP.load(Ordering::SeqCst) || opts.preview {
        EXIT_OK
    } else {
        EXIT_FAIL
    }
}

/// A sign-in stuck in `Busy` this long is cancelled and reported.
const BUSY_WATCHDOG: Duration = Duration::from_secs(90);
/// Fallback XKB state poll period when XKB StateNotify isn't available.
const KBD_POLL_MS: u64 = 250;
/// Poll period when the backend can't expose its file descriptors.
const FALLBACK_POLL_MS: i32 = 25;
/// Slide animation frame period (~120 Hz).
const ANIM_FRAME_MS: i32 = 8;
/// Safety cap for a single wait. Longer than a minute, so on an idle login screen the minute
/// clock tick is the only wake-up (signals arrive through the self-pipe, not by timeout).
const MAX_WAIT_MS: i32 = 120_000;

/// `poll()` timeout for one loop pass: 0 with work queued, one frame while animating, otherwise
/// the time until the earliest deadline (rounded up so the deadline has passed on wake-up).
fn loop_timeout_ms(now: Instant, deadlines: &[Instant], animating: bool, work_queued: bool) -> i32 {
    if work_queued {
        return 0;
    }
    let mut t = MAX_WAIT_MS;
    if animating {
        t = t.min(ANIM_FRAME_MS);
    }
    for d in deadlines {
        let left = d.saturating_duration_since(now);
        let ms = left.as_micros().div_ceil(1000).min(MAX_WAIT_MS as u128) as i32;
        t = t.min(ms);
    }
    t.max(0)
}

/// Combine a loop timeout with a backend timeout (`-1` = none).
fn merge_timeout(ours: i32, backend: i32) -> i32 {
    if backend < 0 {
        ours
    } else {
        ours.min(backend)
    }
}

/// Time until the next wall-clock minute starts (+5 ms so the minute key has changed).
fn ms_until_next_minute() -> Duration {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let into = now.as_millis() % 60_000;
    Duration::from_millis((60_000 - into) as u64 + 5)
}

fn current_minute_key() -> i64 {
    let mut now: libc::time_t = 0;
    unsafe {
        libc::time(&mut now);
    }
    now / 60
}

fn parse_size(raw: &str) -> Option<(u32, u32)> {
    let (a, b) = raw.split_once('x').or_else(|| raw.split_once('X'))?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

fn check_test_guard() -> bool {
    if conf::in_test_harness() && env::var("THANKSOS_GREETER_TEST").ok().as_deref() == Some("1") {
        let disp = env::var("DISPLAY").unwrap_or_default();
        let bus = env::var("DBUS_SYSTEM_BUS_ADDRESS").unwrap_or_default();
        let d0 = disp.split('.').next().unwrap_or("");
        if bus.is_empty()
            || bus.contains("/run/dbus")
            || bus.contains("/var/run/dbus")
            || d0.is_empty()
            || d0 == ":0"
        {
            log_msg("test mode requires a private system bus and hidden display: refusing");
            return false;
        }
    }
    true
}

pub fn __thanksos_applet_main() -> std::process::ExitCode {
    __thanksos_orig_main();
    std::process::ExitCode::SUCCESS
}

fn __thanksos_orig_main() {
    let args: Vec<String> = env::args().skip(1).collect();

    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("thanksos-greeter-rs {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Usage: thanksos-greeter-rs [OPTIONS]\n\
             \n\
             Options:\n\
               --status                  Print installation status JSON (no display/LightDM)\n\
               --check                   Run self-check JSON (no display/LightDM)\n\
               --preview, --test-mode    Interactive preview using MockBackend (safe on hidden Xvfb)\n\
               --demo STATE              Render demo preset (clock|signin|typing|caps|wrong|power|layout|users|other-user|session|a11y|reveal|notice|welcome)\n\
               --shot FILE               Capture PNG and exit\n\
               --time \"YYYY-MM-DD HH:MM\" Fixed clock timestamp for deterministic captures\n\
               --wallpaper PATH          Override background picture\n\
               --avatar PATH             Override primary user avatar\n\
               --user NAME               Primary user name in preview/demo mode\n\
               --users N                 Number of users in preview/demo mode (>=2 enables switcher)\n\
               --state STATE             Initial state in preview mode (clock|signin|typing|caps|users|power|layout|wrong|other-user|session|a11y)\n\
               --fullscreen              Use full primary monitor geometry\n\
               --size WxH                Explicit window geometry in preview mode\n\
               --ui-state FILE           Write live UI state JSON (zero secrets) for automated tests\n\
               --get / --set / --keys    Standard THANKSOS shell config hooks"
        );
        return;
    }

    if args.iter().any(|a| a == "--status") {
        println!("{}", serde_json::to_string_pretty(&conf::status_report()).unwrap_or_default());
        return;
    }

    let cfg = GreeterConfig::load(None);
    if args.iter().any(|a| a == "--check") {
        let (rep, ok) =
            conf::self_check_with_dm(&cfg, ldm::probe_liblightdm(), ldm::probe_thanksos_dm());
        println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
        std::process::exit(if ok { EXIT_OK } else { EXIT_FAIL });
    }

    // Standard THANKSOS shell config hooks (`--get`, `--set`, `--keys`, `--quit`)
    let sock = ipc::socket_path("thanksos-greeter", false);
    let cfg_json = paths::xdg_base(XdgKind::Config)
        .join("thanksos")
        .join("greeter")
        .join("config.json");
    let mut keys = KeyTable::new();
    keys.insert("signin_picture", KeySpec::bool(true, "Blurred picture behind sign-in view"));
    keys.insert("clock_24h", KeySpec::bool(true, "24-hour clock format"));
    keys.insert("show_date", KeySpec::bool(true, "Show date under clock"));
    keys.insert("smooth_text", KeySpec::bool(false, "Smooth anti-aliased text on login screen (off = hard pixels)"));
    keys.insert("show_power", KeySpec::bool(true, "Show power menu button"));
    keys.insert("show_network", KeySpec::bool(false, "Show network indicator"));
    keys.insert("idle_seconds", KeySpec::int(60, 10, 600, "Idle timeout back to clock curtain"));
    if let Some(code) = cli::try_offline_hooks(&args, &sock, &cfg_json, &keys) {
        std::process::exit(code);
    }

    let arg_val = |flag: &str| -> Option<String> {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };

    let demo = arg_val("--demo");
    let shot = arg_val("--shot").map(PathBuf::from);
    let preview = args.iter().any(|a| a == "--preview" || a == "--test-mode");
    let _fullscreen = args.iter().any(|a| a == "--fullscreen");
    let wallpaper = arg_val("--wallpaper").map(PathBuf::from);
    let avatar = arg_val("--avatar").unwrap_or_default();
    let user = arg_val("--user").unwrap_or_else(|| "alex".to_string());
    let users_n: usize = arg_val("--users")
        .and_then(|s| s.parse().ok())
        .unwrap_or({
            if matches!(demo.as_deref(), Some("users" | "other-user")) {
                2
            } else {
                1
            }
        });
    let time_str = arg_val("--time").or_else(|| {
        if demo.is_some() {
            Some("2026-12-02 10:24".to_string())
        } else {
            None
        }
    });
    let size_override = arg_val("--size").and_then(|s| parse_size(&s));
    let ui_state = arg_val("--ui-state")
        .map(PathBuf::from)
        .or_else(|| {
            conf::in_test_harness()
                .then(|| env::var("THANKSOS_GREETER_UI_STATE").ok())
                .flatten()
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
        });
    let start_state = arg_val("--state");

    let opts = RunOpts {
        preview: preview || demo.is_some(),
        demo: demo.clone(),
        shot: shot.clone(),
        wallpaper,
        multi_user: users_n > 1,
        time_str,
        size_override,
        ui_state,
    };

    // --demo mode: strictly hidden display only, with --shot
    if let Some(ref demo_name) = demo {
        let disp = env::var("DISPLAY").unwrap_or_default();
        let d0 = disp.split('.').next().unwrap_or("");
        if d0.is_empty() || d0 == ":0" || shot.is_none() {
            log_msg("--demo draws only on a hidden screen, with --shot FILE");
            std::process::exit(EXIT_USAGE);
        }
        let mut backend = MockBackend::new(&user, opts.multi_user, &avatar);
        if demo_name == "clock" {
            if let Some(u) = backend.users_list.first_mut() {
                u.logged_in = false;
            }
        }
        let dn = demo_name.clone();
        let code = run_with_backend(backend, cfg, &opts, move |ctl| {
            apply_demo_preset(&dn, ctl);
        });
        std::process::exit(code);
    }

    // --preview / --test-mode: interactive MockBackend (never touches LightDM!)
    if preview {
        let backend = MockBackend::new(&user, opts.multi_user, &avatar);
        let st = start_state.clone();
        let has_shot = opts.shot.is_some();
        let code = run_with_backend(backend, cfg, &opts, move |ctl| {
            // Ensure preview has 2 layouts (ENG + УКР) so layout switcher & Ctrl+Shift work everywhere
            if ctl.model.layout_codes.len() < 2 {
                ctl.model.layout_codes = vec!["us".to_string(), "ua".to_string()];
                ctl.model.layout_items = vec![
                    ("ENG".to_string(), "English (US)".to_string()),
                    ("УКР".to_string(), "Ukrainian".to_string()),
                ];
                ctl.model.layout_label = "ENG".to_string();
                ctl.model.layout_index = 0;
            }
            if let Some(ref s) = st {
                apply_demo_preset(s, ctl);
                if ctl.model.state == ViewState::Signin && !ctl.in_signin_auth {
                    // Ready for live typing in preview
                    let _ = ctl.backend.authenticate(ctl.selected_user_name().as_deref());
                    ctl.in_signin_auth = true;
                    ctl.pump_backend();
                }
            } else if has_shot {
                // Default --test-mode --shot renders the full sign-in screen
                apply_demo_preset("signin", ctl);
            } else {
                // Interactive preview starts on clock curtain unless --state given
                ctl.model.state = ViewState::Lock;
                ctl.model.slide = 0.0;
            }
        });
        std::process::exit(code);
    }

    // Real display manager greeter mode (fail-closed!):
    // Prefer native `thanksos-dm` over inherited Unix socketpair (`THANKSOS_DM_FD`),
    // keeping `RealLightDmBackend` fallback when `LIGHTDM_TO_SERVER_FD` is present.
    if !check_test_guard() {
        std::process::exit(EXIT_GUARD);
    }
    if env::var_os("THANKSOS_DM_FD").is_some() {
        let mut backend = match ThanksOSDmBackend::from_env() {
            Ok(b) => b,
            Err(e) => {
                log_msg(&format!("failed to initialize thanksos-dm backend: {e}"));
                std::process::exit(EXIT_FAIL);
            }
        };
        backend.set_stop_flag(&STOP);
        let code = run_with_backend(backend, cfg, &opts, |_| {});
        std::process::exit(code);
    }
    if env::var_os("LIGHTDM_TO_SERVER_FD").is_none() || env::var_os("LIGHTDM_FROM_SERVER_FD").is_none() {
        log_msg(
            "not started by a display manager (missing THANKSOS_DM_FD or LIGHTDM_TO_SERVER_FD / LIGHTDM_FROM_SERVER_FD)",
        );
        std::process::exit(EXIT_USAGE);
    }

    let backend = match RealLightDmBackend::open() {
        Ok(b) => b,
        Err(e) => {
            log_msg(&format!("failed to initialize liblightdm: {e}"));
            std::process::exit(EXIT_FAIL);
        }
    };
    let code = run_with_backend(backend, cfg, &opts, |_| {});
    std::process::exit(code);
}

/// Re-read the core key map (shortcut keys) and reopen the Xlib XKB handle (its keymap cache
/// and the `NumLock` virtual modifier) after a keymap change.
fn refresh_keymaps(conn: &RustConnection, pkeys: &mut PhysicalKeys, xkb_h: &mut Option<XkbHandle>) {
    *pkeys = PhysicalKeys::from_connection(conn);
    if let Some(mut xh) = XkbHandle::open() {
        xh.set_numlock_vmod(xkb::numlock_vmod_mask(conn));
        *xkb_h = Some(xh);
    }
}

// ---------------------------------------------------------------------------
// Comprehensive Unit + Pixel + Live X11 xtest Integration Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "../tests/unit/src/lib__tests.rs"]
mod tests;
