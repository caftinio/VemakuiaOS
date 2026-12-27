"""Test categories for the ThanksOS workspace.

Every workspace crate must be in exactly one category (see check mode).
Usage:
  test_categories.py check
  test_categories.py names
  test_categories.py packages <category>
  test_categories.py init <tsv>
  test_categories.py mark <tsv> <category> <status>
"""
import re
import sys

CATEGORIES = [
    ("core-common", ["thanksos-common-rs"]),
    ("core-system", [
        "thanksos-cap", "thanksos-ui", "thanksos-bootlogo",
        "thanksos-btrfs-rs", "thanksos-bpf", "thanksos-archive-core",
    ]),
    ("boot-and-login", [
        "thanksos-dm-rs", "thanksos-greeter-rs", "thanksos-lockscreen-rs",
        "thanksos-splash-rs", "thanksos-bootctl-rs", "thanksos-icons-rs",
    ]),
    ("session-and-wm", [
        "thanksos-session-rs", "thanksos-wm-rs", "thanksos-alttab-rs",
        "thanksos-osd-rs",
    ]),
    ("desktop-shell", [
        "thanksos-shell-rs", "thanksos-shell-bin", "thanksos-desktop-rs",
        "thanksos-taskbar-rs", "thanksos-startmenu-rs",
        "thanksos-search-ui-rs", "thanksos-searchd-rs",
    ]),
    ("tray-clipboard-agents", [
        "thanksos-tray-rs", "thanksos-clipboard-rs", "thanksos-edge-grab-rs",
        "thanksos-window-memory-rs", "thanksos-watchers-rs",
        "thanksos-polkit-agent-rs", "thanksos-network-agent-rs",
    ]),
    ("settings", ["thanksos-settings-rs", "thanksos-hwsetup-rs"]),
    ("hardware", [
        "thanksos-network-rs", "thanksos-sound-rs", "thanksos-power-rs",
        "thanksos-devices-rs", "thanksos-accounts-rs",
    ]),
    ("file-tools", [
        "thanksos-explorer-rs", "thanksos-filedialog-rs",
        "thanksos-archive-rs", "thanksos-arcworker-rs",
    ]),
    ("user-apps", [
        "thanksos-terminal-rs", "thanksos-snip-rs", "thanksos-taskmgr-rs",
    ]),
    ("admin-security", [
        "thanksos-helperd-rs", "thanksos-setup-rs", "thanksos-diskmgmt-rs",
        "thanksos-services-rs", "thanksos-firewall-rs", "thanksos-sysprop-rs",
    ]),
]


def workspace_members():
    text = open("Cargo.toml").read()
    m = re.search(r"members\s*=\s*\[(.*?)\]", text, re.S)
    if not m:
        raise SystemExit("cannot read workspace members from Cargo.toml")
    members = re.findall(r'"([^"]+)"', m.group(1))
    return [p.rstrip("/").split("/")[-1] for p in members]


def cmd_check():
    members = set(workspace_members())
    seen = {}
    for cat, pkgs in CATEGORIES:
        for p in pkgs:
            seen.setdefault(p, []).append(cat)
    missing = sorted(members - set(seen))
    extra = sorted(set(seen) - members)
    dup = sorted(p for p, cats in seen.items() if len(cats) > 1)
    if missing:
        print("ERROR: crates not in any test category: " + ", ".join(missing))
    if extra:
        print("ERROR: categories list crates not in workspace: " + ", ".join(extra))
    if dup:
        print("ERROR: crates in more than one test category: " + ", ".join(dup))
    if missing or extra or dup:
        return 1
    print("Category check: %d crates in %d categories, all covered once." % (len(members), len(CATEGORIES)))
    for cat, pkgs in CATEGORIES:
        print("  %-24s %d crates" % (cat, len(pkgs)))
    return 0


def main():
    args = sys.argv[1:]
    if not args:
        raise SystemExit(__doc__)
    cmd = args[0]
    if cmd == "check":
        raise SystemExit(cmd_check())
    if cmd == "names":
        for cat, _ in CATEGORIES:
            print(cat)
        return
    if cmd == "packages":
        for cat, pkgs in CATEGORIES:
            if cat == args[1]:
                print(" ".join("-p " + p for p in pkgs))
                return
        raise SystemExit("unknown category: " + args[1])
    if cmd == "init":
        with open(args[1], "w") as f:
            for cat, _ in CATEGORIES:
                f.write(cat + "\tnot run\n")
        return
    if cmd == "mark":
        path, cat, status = args[1], args[2], args[3]
        lines = []
        found = False
        for line in open(path):
            name = line.rstrip("\n").split("\t")[0]
            if name == cat:
                lines.append(cat + "\t" + status + "\n")
                found = True
            else:
                lines.append(line)
        if not found:
            raise SystemExit("unknown category: " + cat)
        with open(path, "w") as f:
            f.writelines(lines)
        return
    raise SystemExit("unknown command: " + cmd)


if __name__ == "__main__":
    main()
