// Tests moved from src/rules.rs (module `tests`). Compiled only in test builds.
use super::*;
use crate::accounts::{Group, State, User};

fn sample_state() -> State {
    let alice = User {
        name: "alice".into(),
        uid: 1000,
        real_name: "Alice".into(),
        home: "/home/alice".into(),
        shell: "/bin/bash".into(),
        account_type: A::ADMINISTRATOR,
        groups: vec!["alice".into(), "sudo".into()],
        signed_in: true,
        me: true,
        known: true,
        ..User::default()
    };
    let bob = User {
        name: "bob".into(),
        uid: 1001,
        real_name: "Bob".into(),
        home: "/home/bob".into(),
        shell: "/bin/bash".into(),
        account_type: A::STANDARD,
        groups: vec!["bob".into(), "users".into()],
        signed_in: false,
        me: false,
        known: true,
        ..User::default()
    };
    State {
        users: vec![alice, bob],
        me_name: Some("alice".into()),
        groups: vec![
            Group {
                name: "sudo".into(),
                gid: 27,
                members: vec!["alice".into()],
                listed_members: vec!["alice".into()],
                primary_of: Vec::new(),
                description: A::group_word("sudo").into(),
            },
            Group {
                name: "bob".into(),
                gid: 1001,
                members: vec!["bob".into()],
                listed_members: Vec::new(),
                primary_of: vec!["bob".into()],
                description: String::new(),
            },
            Group {
                name: "devs".into(),
                gid: 1050,
                members: vec!["bob".into()],
                listed_members: vec!["bob".into()],
                primary_of: Vec::new(),
                description: "Developers".into(),
            },
        ],
        ..State::default()
    }
}

#[test]
fn test_hard_blocks() {
    let st = sample_state();
    let alice = st.user("alice").unwrap();
    let bob = st.user("bob").unwrap();

    // Hard blocks on signed-in / own account & last admin
    assert!(!delete(&st, alice, true).ok);
    assert!(!rename(&st, alice).ok);
    assert!(!set_locked(&st, alice, true).ok);
    assert!(!set_type(&st, alice, A::STANDARD).ok);
    assert!(!force_change(&st, alice).ok);

    // Another signed-out standard user CAN be deleted (with typed confirmation) / disabled / renamed
    let dv = delete(&st, bob, true);
    assert!(dv.ok);
    assert_eq!(dv.level, Level::Typed);
    assert_eq!(dv.typed.as_deref(), Some("bob"));
    assert!(rename(&st, bob).ok);
    assert!(set_locked(&st, bob, true).ok);

    // Anti-target-swap binding
    let mut st2 = st.clone();
    st2.users[1].uid = 1099;
    assert!(confirm_problem(&st2, &dv, Some("bob")).is_some());
    assert!(confirm_problem(&st, &dv, Some("bob")).is_none());
    assert!(confirm_problem(&st, &dv, Some("wrong")).is_some());

    // Builtin group delete/rename blocked
    assert!(!group_delete(&st, "sudo", true).ok);
    assert!(!group_rename(&st, "sudo", true).ok);
    assert!(group_delete(&st, "devs", true).ok);
    assert!(!group_delete(&st, "devs", false).ok);

    // Running processes block both Delete and Keep Files
    let mut st_proc = st.clone();
    st_proc.users[1].has_processes = true;
    assert!(!delete(&st_proc, &st_proc.users[1], true).ok);
    assert!(!delete(&st_proc, &st_proc.users[1], false).ok);
    assert!(!keep_files(&st_proc, &st_proc.users[1], true).ok);

    // Typed confirmation cannot be bypassed with None
    assert!(confirm_problem(&st, &dv, None).is_some());

    // New powerful groups require typed confirmation & warning
    let mut st_grp = st.clone();
    for gname in [
        "nopasswdlogin",
        "input",
        "incus-admin",
        "systemd-journal",
        "kmem",
        "wheel",
    ] {
        st_grp.groups.push(Group {
            name: gname.into(),
            gid: 900,
            members: Vec::new(),
            listed_members: Vec::new(),
            primary_of: Vec::new(),
            description: A::group_word(gname).into(),
        });
        let gv = group_member(&st_grp, &st_grp.users[1], gname, true, true);
        assert!(gv.ok);
        assert_eq!(gv.level, Level::Typed, "{gname} must require typed confirm");
        assert_eq!(gv.typed.as_deref(), Some("bob"));
    }
}
