//! i18n helpers for `thanksos-sysprop-rs`: delegates to `thanksos_common_rs::i18n`
//! without mutating backend schemas or IDs.

use std::borrow::Cow;

pub fn reload() {
    let _ = thanksos_common_rs::i18n::reload_active_locale();
}

pub fn is_en() -> bool {
    thanksos_common_rs::i18n::current_locale() == "en"
}

pub fn tr(key: &'static str) -> &'static str {
    thanksos_common_rs::i18n::tr(key)
}

pub fn tr_dyn<'a>(s: &'a str) -> Cow<'a, str> {
    if is_en() {
        return Cow::Borrowed(s);
    }
    let cat = thanksos_common_rs::i18n::tr_dyn(s);
    if cat.as_ref() != s {
        return cat;
    }
    if let Some(rest) = s.strip_prefix("Compressed swap in RAM (").and_then(|x| x.strip_suffix(')')) {
        return Cow::Owned(tr("Compressed swap in RAM ({0})").replace("{0}", rest));
    }
    if let Some(rest) = s.strip_suffix(" on the system drive") {
        return Cow::Owned(tr("{0} on the system drive").replace("{0}", rest));
    }
    if let Some(rest) = s.strip_suffix(" (yours)") {
        return Cow::Owned(tr("{0} (yours)").replace("{0}", rest));
    }
    if let Some(code) = s.strip_prefix("The package manager stopped with exit code ").and_then(|x| x.strip_suffix('.')) {
        return Cow::Owned(tr("The package manager stopped with exit code {0}.").replace("{0}", code));
    }
    if let Some(rest) = s.strip_prefix("Managed by ") {
        return Cow::Owned(tr("Managed by {0}").replace("{0}", rest));
    }
    if let Some(rest) = s.strip_prefix("Set by ") {
        return Cow::Owned(tr("Set by {0}").replace("{0}", rest));
    }
    if let Some(rest) = s.strip_prefix("From the package file ") {
        if let Some((p, _)) = rest.split_once(": set a system variable of the same name to override it") {
            return Cow::Owned(
                tr("From the package file {0}: set a system variable of the same name to override it")
                    .replace("{0}", p),
            );
        }
    }
    Cow::Borrowed(s)
}

fn tr_if_known_key(s: &str) -> &str {
    match s {
        "Installing..." => tr("Installing..."),
        "Port 22/tcp: Allowed (firewall on)" => tr("Port 22/tcp: Allowed (firewall on)"),
        "Port 22/tcp: Blocked (firewall on)" => tr("Port 22/tcp: Blocked (firewall on)"),
        "Port 22/tcp: Not filtered (firewall off)" => tr("Port 22/tcp: Not filtered (firewall off)"),
        "Port 22/tcp: Firewall status unknown" => tr("Port 22/tcp: Firewall status unknown"),
        "Unknown" => tr("Unknown"),
        "Running" => tr("Running"),
        "On" => tr("On"),
        "Off" => tr("Off"),
        "Local" => tr("Local"),
        _ => s,
    }
}

/// The detail lines under an SSH access error: the steps it could not undo or had already done
/// read in the user's language; tool output (apt, systemd) stays as it came.
pub fn ssh_detail_tr(detail: &str) -> String {
    if is_en() {
        return detail.to_string();
    }
    detail
        .lines()
        .map(|l| {
            if let Some(rest) = l.strip_prefix("Could not undo: ") {
                tr("Could not undo: {0}").replace("{0}", rest)
            } else if let Some(rest) = l.strip_prefix("Already done: ") {
                tr("Already done: {0}").replace("{0}", rest)
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Status-line text for an "Enable / disable SSH access" step.
pub fn ssh_access_status(stage: &crate::remote_ssh::AccessStage) -> String {
    let (key, pct) = stage.text();
    let t = match key {
        "Waiting for the administrator password..." => tr("Waiting for the administrator password..."),
        "Preparing the installation..." => tr("Preparing the installation..."),
        "Refreshing the package lists..." => tr("Refreshing the package lists..."),
        "Downloading... {0}%" => tr("Downloading... {0}%"),
        "Installing... {0}%" => tr("Installing... {0}%"),
        "Starting the SSH server..." => tr("Starting the SSH server..."),
        "Opening port 22/tcp in the firewall..." => tr("Opening port 22/tcp in the firewall..."),
        "Stopping the SSH server..." => tr("Stopping the SSH server..."),
        "Removing the firewall rule for port 22/tcp..." => tr("Removing the firewall rule for port 22/tcp..."),
        other => other,
    };
    match pct {
        Some(p) => t.replace("{0}", &p.to_string()),
        None => t.to_string(),
    }
}

pub fn format_size(bytes: u64) -> String {
    let raw = crate::sysinfo::format_size(bytes);
    if is_en() {
        return raw;
    }
    if let Some(n) = raw.strip_suffix(" GB") {
        format!("{n} {}", tr("GB"))
    } else if let Some(n) = raw.strip_suffix(" MB") {
        format!("{n} {}", tr("MB"))
    } else if let Some(n) = raw.strip_suffix(" KB") {
        format!("{n} {}", tr("KB"))
    } else if let Some(n) = raw.strip_suffix(" B") {
        format!("{n} {}", tr("B"))
    } else {
        raw
    }
}

pub fn mb_unit() -> &'static str {
    tr("MB")
}

pub fn unit_priority(mb: u64, priority: i32) -> String {
    if is_en() {
        format!("{mb} (priority {priority})")
    } else {
        tr("{0} MB (priority {1})")
            .replace("{0}", &mb.to_string())
            .replace("{1}", &priority.to_string())
    }
}

pub fn restore_detail_tr(st: &serde_json::Value) -> String {
    if is_en() {
        return crate::sysinfo::restore_detail(st);
    }
    if let Some(err) = st.get("error").and_then(serde_json::Value::as_str) {
        return tr("Restore points do not answer: {0}").replace("{0}", err);
    }
    let prot = st.get("protection").and_then(serde_json::Value::as_bool).unwrap_or(false);
    let n = st.get("points").and_then(serde_json::Value::as_u64).unwrap_or(0);
    let mut text = if !prot && n == 0 {
        tr("Protection is off: no restore points are made.").to_string()
    } else if n == 0 {
        tr("No restore points yet.").to_string()
    } else {
        let used = st
            .get("used_bytes")
            .and_then(serde_json::Value::as_u64)
            .map(format_size)
            .unwrap_or_else(|| tr("space not measured yet").into());
        let mut s = if n == 1 {
            tr("1 restore point, using {0}").replace("{0}", &used)
        } else {
            tr("{0} restore points, using {1}")
                .replace("{0}", &n.to_string())
                .replace("{1}", &used)
        };
        if let Some(new) = st.get("newest").and_then(serde_json::Value::as_object) {
            let when = new
                .get("time")
                .and_then(serde_json::Value::as_f64)
                .map(crate::sysinfo::format_timestamp)
                .or_else(|| new.get("created").and_then(serde_json::Value::as_str).map(String::from))
                .unwrap_or_default();
            let desc = new.get("description").and_then(serde_json::Value::as_str).unwrap_or("");
            s.push_str(&tr("; newest: {0} {1}").replace("{0}", &when).replace("{1}", desc));
        }
        format!("{}.", s.trim_end())
    };
    if let Some(id) = st
        .get("pending")
        .and_then(|p| p.get("id"))
        .and_then(serde_json::Value::as_str)
    {
        text.push('\n');
        text.push_str(&tr("A restore to {0} runs at the next start.").replace("{0}", id));
    }
    if !crate::sysinfo::restore_helper_ok(st) {
        text.push('\n');
        text.push_str(tr(crate::sysinfo::RESTORE_NO_HELPER));
    }
    text
}

pub fn source_list_tr(from: &str) -> String {
    if is_en() {
        return from.to_string();
    }
    from.split("; ")
        .map(|part| tr_dyn(part).into_owned())
        .collect::<Vec<_>>()
        .join("; ")
}

pub fn helper_reason_tr(raw: &str) -> String {
    if is_en() {
        return raw.to_string();
    }
    let clean = raw
        .trim_end()
        .strip_suffix(" (it reads the boot menu, which only root may read, and changes it).")
        .unwrap_or(raw);
    let head = tr_dyn(clean);
    let head_t = head.trim_end().trim_end_matches('.');
    tr("{0} (it reads the boot menu, which only root may read, and changes it).")
        .replace("{0}", head_t)
}

pub fn risk_words_tr(kind: crate::rules::RiskKind, name: &str) -> (String, &'static str) {
    if is_en() {
        return kind.words(name);
    }
    match kind {
        crate::rules::RiskKind::Session => (
            tr("{0} is set by the sign-in itself (LightDM, systemd, your account).")
                .replace("{0}", name),
            tr("If it is wrong, the next sign-in may show no windows at all or lose your files' places."),
        ),
        crate::rules::RiskKind::Loader => (
            tr("{0} makes programs load or run extra code first (a library, module, plugin or start-up script).")
                .replace("{0}", name),
            tr("Wrong code there can stop programs, sudo and the sign-in from starting, and it runs with the rights of every account that signs in."),
        ),
        crate::rules::RiskKind::Path => (
            tr("{0} decides where every command is found.").replace("{0}", name),
            tr("Without /usr/bin and /bin the sign-in, sudo and most commands are not found; a folder in front of the system's own (or a relative one) runs its programs instead of the real commands, also for root sign-ins."),
        ),
    }
}

#[cfg(test)]
pub(crate) static TEST_LOCALE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
#[path = "../tests/unit/src/i18n__tests.rs"]
mod tests;
