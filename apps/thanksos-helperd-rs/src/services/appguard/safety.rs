//! Programs whose rules need more than a click: system programs that keep the network, time,
//! updates or remote access working, and interpreters that run many programs at once.

/// A program the user may block only after a red warning and the switch-level password.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Critical {
    pub what: &'static str,
    pub en: &'static str,
    pub uk: &'static str,
}

const CRITICAL: &[(&str, Critical)] = &[
    ("/usr/lib/systemd/systemd-resolved", Critical {
        what: "resolver",
        en: "Every program on this PC finds names through this one. Blocking it stops name lookups for all of them.",
        uk: "Усі програми на цьому ПК шукають імена через неї. Блокування зупинить пошук імен для всіх.",
    }),
    ("/usr/sbin/NetworkManager", Critical {
        what: "network",
        en: "This program connects the PC to networks. Blocking it can drop Wi-Fi and wired connections.",
        uk: "Ця програма підключає ПК до мереж. Блокування може розірвати Wi-Fi та дротові з'єднання.",
    }),
    ("/usr/lib/systemd/systemd-networkd", Critical {
        what: "network",
        en: "This program configures the network. Blocking it can leave the PC without addresses.",
        uk: "Ця програма налаштовує мережу. Блокування може залишити ПК без адрес.",
    }),
    ("/usr/sbin/dhclient", Critical {
        what: "dhcp",
        en: "This program gets the PC its network address. Blocking it can disconnect the PC.",
        uk: "Ця програма отримує адресу ПК у мережі. Блокування може відключити ПК.",
    }),
    ("/usr/lib/systemd/systemd-timesyncd", Critical {
        what: "time",
        en: "This program keeps the clock right. A wrong clock breaks secure websites and updates.",
        uk: "Ця програма тримає годинник точним. Неточний час ламає захищені сайти та оновлення.",
    }),
    ("/usr/sbin/chronyd", Critical {
        what: "time",
        en: "This program keeps the clock right. A wrong clock breaks secure websites and updates.",
        uk: "Ця програма тримає годинник точним. Неточний час ламає захищені сайти та оновлення.",
    }),
    ("/usr/lib/apt/methods/", Critical {
        what: "updates",
        en: "System updates download through this program. Blocking it stops security updates.",
        uk: "Оновлення системи завантажуються через цю програму. Блокування зупинить оновлення безпеки.",
    }),
    ("/usr/libexec/thanksos/", Critical {
        what: "thanksos",
        en: "This is part of ThanksOS. Blocking it can stop updates or system features.",
        uk: "Це частина ThanksOS. Блокування може зупинити оновлення або функції системи.",
    }),
    ("/usr/sbin/sshd", Critical {
        what: "ssh",
        en: "Remote access to this PC goes through this program.",
        uk: "Віддалений доступ до цього ПК працює через цю програму.",
    }),
    ("/usr/bin/ssh", Critical {
        what: "ssh",
        en: "Remote sessions and some backups go through this program.",
        uk: "Віддалені сеанси та деякі резервні копії працюють через цю програму.",
    }),
];

/// The game store client by file name: it lives in many places.
const STORE_CLIENT: Critical = Critical {
    what: "store",
    en: "This is the game store client. Blocking it stops game downloads, updates and online play that needs it.",
    uk: "Це клієнт магазину ігор. Блокування зупинить завантаження ігор, оновлення та онлайн-гру, якій він потрібен.",
};

/// System units that keep the network, names, time or remote access working.
const CRITICAL_UNITS: &[(&str, &str)] = &[
    ("ssh", "ssh"),
    ("sshd", "ssh"),
    ("NetworkManager", "network"),
    ("systemd-networkd", "network"),
    ("systemd-resolved", "resolver"),
    ("systemd-timesyncd", "time"),
    ("chrony", "time"),
    ("chronyd", "time"),
    ("wpa_supplicant", "network"),
    ("iwd", "network"),
    ("dhcpcd", "dhcp"),
    ("ModemManager", "network"),
];

/// System users whose traffic keeps the PC reachable or up to date.
const CRITICAL_USERS: &[(&str, &str)] =
    &[("root", "root"), ("systemd-resolve", "resolver"), ("systemd-network", "network"), ("systemd-timesync", "time"), ("_apt", "updates")];

/// Never blockable: the system itself.
pub fn untouchable(path: &str) -> bool {
    matches!(merged_usr(path).as_str(), "/usr/lib/systemd/systemd" | "/usr/sbin/init")
}

/// The path a merged-/usr system gives a program: `/bin/ssh` is `/usr/bin/ssh`.
pub fn merged_usr(path: &str) -> String {
    for (old, new) in [("/bin/", "/usr/bin/"), ("/sbin/", "/usr/sbin/"), ("/lib/", "/usr/lib/"), ("/lib64/", "/usr/lib64/")] {
        if let Some(rest) = path.strip_prefix(old) {
            return format!("{new}{rest}");
        }
    }
    path.to_string()
}

/// The exact program paths of the critical list (prefix entries such as `/usr/libexec/thanksos/`
/// left out): what a rule's file is compared with by identity.
pub fn critical_files() -> impl Iterator<Item = &'static str> {
    CRITICAL.iter().map(|(p, _)| *p).filter(|p| !p.ends_with('/'))
}

/// A `service` rule on a critical unit (`ssh.service`, `ssh@x.service`, any `thanksos-*` unit).
pub fn critical_unit(unit: &str) -> Option<Critical> {
    let stem = unit.strip_suffix(".service").unwrap_or(unit);
    let stem = stem.split_once('@').map_or(stem, |(s, _)| s);
    let what = CRITICAL_UNITS.iter().find(|(u, _)| *u == stem).map(|(_, w)| *w);
    let what = what.or_else(|| stem.starts_with("thanksos-").then_some("thanksos"))?;
    Some(Critical {
        what,
        en: "This system service keeps the network, name lookups, time or remote access working. Blocking it can cut this PC off.",
        uk: "Ця системна служба підтримує мережу, пошук імен, час або віддалений доступ. Блокування може відрізати цей ПК.",
    })
}

/// A `uid` rule on root or a system user that keeps the network working (`name` is the rule's
/// text, `uid` what it resolves to).
pub fn critical_user(name: &str, uid: Option<u32>) -> Option<Critical> {
    let what = if uid == Some(0) { Some("root") } else { CRITICAL_USERS.iter().find(|(n, _)| *n == name).map(|(_, w)| *w) }?;
    Some(Critical {
        what,
        en: "Programs of this system user keep the network, updates or the system itself working. Blocking them can cut this PC off.",
        uk: "Програми цього системного користувача підтримують мережу, оновлення або саму систему. Блокування може відрізати цей ПК.",
    })
}

pub fn critical(path: &str) -> Option<Critical> {
    let p = merged_usr(path);
    for (prefix, c) in CRITICAL {
        if p == *prefix || (prefix.ends_with('/') && p.starts_with(prefix)) {
            return Some(*c);
        }
    }
    let base = p.rsplit('/').next().unwrap_or("");
    let store = matches!(base, "steam" | "steamwebhelper" | "steam.sh")
        && (p.contains("/steam") || p.starts_with("/usr/games/") || p.starts_with("/usr/bin/"));
    store.then_some(STORE_CLIENT)
}

/// A program that runs other programs: a rule on it hits all of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interpreter {
    pub kind: &'static str,
    pub en: String,
    pub uk: String,
}

pub fn interpreter(path: &str) -> Option<Interpreter> {
    let base = path.rsplit('/').next().unwrap_or(path);
    let stem = base.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    let (kind, en_name, uk_name) = match stem {
        "python" | "pypy" => ("python", "Python", "Python"),
        "node" | "nodejs" | "bun" | "deno" => ("javascript", "JavaScript", "JavaScript"),
        "java" => ("java", "Java", "Java"),
        "bash" | "sh" | "dash" | "zsh" | "fish" | "ksh" => ("shell", "shell script", "сценарій оболонки"),
        "perl" => ("perl", "Perl", "Perl"),
        "ruby" => ("ruby", "Ruby", "Ruby"),
        "php" => ("php", "PHP", "PHP"),
        "lua" | "luajit" => ("lua", "Lua", "Lua"),
        "mono" | "dotnet" => ("dotnet", ".NET", ".NET"),
        "electron" => ("electron", "Electron", "Electron"),
        "wine" | "wine64" | "wine-preloader" | "wine64-preloader" | "wineserver" => {
            ("wine", "Windows program", "Windows-програму")
        }
        _ if base.starts_with("ld-linux") => ("loader", "program", "програму"),
        _ => return None,
    };
    Some(Interpreter {
        kind,
        en: format!(
            "Blocking {base} blocks every {en_name} program. Put the rule on the program that starts it instead, with \"and the programs it starts\"."
        ),
        uk: format!(
            "Блокування {base} блокує кожну {uk_name} програму. Краще застосуйте правило до програми, яка її запускає, з параметром «і програми, які вона запускає»."
        ),
    })
}

#[cfg(test)]
#[path = "../../../tests/unit/src/services/appguard/safety__tests.rs"]
mod tests;
