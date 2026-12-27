// Tests moved from src/pam.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_probe_libpam_resolves_all_symbols() {
    let syms = probe_libpam().expect("libpam.so.0 should load and export all symbols");
    assert!(syms.contains(&"pam_start"));
    assert!(syms.contains(&"pam_authenticate"));
    assert!(syms.contains(&"pam_acct_mgmt"));
    assert!(syms.contains(&"pam_setcred"));
    assert!(syms.contains(&"pam_open_session"));
    assert!(syms.contains(&"pam_close_session"));
    assert!(syms.contains(&"pam_getenvlist"));
    assert!(syms.contains(&"pam_end"));
    assert!(syms.contains(&"pam_chauthtok"));
    assert_eq!(syms.len(), 13);
}

#[test]
fn test_secret_string_wipe_full_capacity_and_redacted_debug() {
    let mut buf = Vec::with_capacity(64);
    buf.extend_from_slice(b"super-secret-123-extra-bytes-in-spare-cap");
    buf.truncate(16);
    let mut s = SecretString::from_bytes(buf);
    assert_eq!(format!("{s:?}"), "SecretString([REDACTED])");
    assert_eq!(s.as_str(), "super-secret-123");
    let cap = s.0.capacity();
    assert!(cap >= 64);
    s.wipe();
    assert!(s.as_bytes().is_empty());
    // Verify full 0..cap backing memory was wiped to 0.
    let raw_cap = unsafe { std::slice::from_raw_parts(s.0.as_ptr(), cap) };
    assert!(raw_cap.iter().all(|&b| b == 0));
}

#[test]
fn test_canonical_pam_user_validation() {
    assert_eq!(validate_canonical_pam_user(Some("alice"), None).unwrap(), "alice");
    assert_eq!(
        validate_canonical_pam_user(Some("alice"), Some("alice")).unwrap(),
        "alice"
    );
    // Empty / missing / invalid chars must fail closed
    assert!(validate_canonical_pam_user(None, None).is_err());
    assert!(validate_canonical_pam_user(Some(""), None).is_err());
    assert!(validate_canonical_pam_user(Some(".."), None).is_err());
    assert!(validate_canonical_pam_user(Some("../root"), None).is_err());
    assert!(validate_canonical_pam_user(Some("alice:0:0"), None).is_err());
    assert!(validate_canonical_pam_user(Some("-evil"), None).is_err());
    assert!(validate_canonical_pam_user(Some("alice\0bob"), None).is_err());
    // Unexpected autologin remap MUST be rejected
    assert!(validate_canonical_pam_user(Some("root"), Some("alice")).is_err());
}

struct ScriptedConv {
    answers: Vec<Vec<u8>>,
    seen_prompts: std::rc::Rc<std::cell::RefCell<Vec<(String, bool)>>>,
    messages: std::rc::Rc<std::cell::RefCell<Vec<(String, bool)>>>,
}

impl Conversation for ScriptedConv {
    fn prompt(&mut self, text: &str, secret: bool) -> Option<SecretString> {
        self.seen_prompts.borrow_mut().push((text.to_string(), secret));
        if self.answers.is_empty() {
            None
        } else {
            Some(SecretString::from_bytes(self.answers.remove(0)))
        }
    }
    fn message(&mut self, text: &str, is_error: bool) {
        self.messages.borrow_mut().push((text.to_string(), is_error));
    }
}

fn call_conv(holder: &mut ConvHolder, msgs: &[(c_int, &str)]) -> (c_int, Vec<Option<Vec<u8>>>) {
    let cstrs: Vec<CString> = msgs.iter().map(|(_, t)| CString::new(*t).unwrap()).collect();
    let pm: Vec<PamMessage> = msgs
        .iter()
        .zip(&cstrs)
        .map(|((style, _), c)| PamMessage {
            msg_style: *style,
            msg: c.as_ptr(),
        })
        .collect();
    let mut ptrs: Vec<*const PamMessage> = pm.iter().map(|m| m as *const PamMessage).collect();
    let mut resp_ptr: *mut PamResponse = ptr::null_mut();
    let rc = unsafe {
        pam_conv_callback(
            msgs.len() as c_int,
            ptrs.as_mut_ptr(),
            &mut resp_ptr,
            (holder as *mut ConvHolder).cast::<c_void>(),
        )
    };
    let mut out = Vec::new();
    if !resp_ptr.is_null() {
        for i in 0..msgs.len() {
            unsafe {
                let r = (*resp_ptr.add(i)).resp;
                if r.is_null() {
                    out.push(None);
                } else {
                    out.push(Some(CStr::from_ptr(r).to_bytes().to_vec()));
                    libc::free(r.cast());
                }
            }
        }
        unsafe { libc::free(resp_ptr.cast()) };
    }
    (rc, out)
}

#[test]
fn test_pam_conv_callback_rejects_embedded_nul_password() {
    let prompts = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut holder = ConvHolder {
        conv: Box::new(ScriptedConv {
            answers: vec![b"pass\0word".to_vec()],
            seen_prompts: prompts.clone(),
            messages: Default::default(),
        }),
        interactive: true,
    };
    let (rc, out) = call_conv(&mut holder, &[(PAM_PROMPT_ECHO_OFF, "Password:")]);
    assert_eq!(rc, PAM_CONV_ERR);
    assert!(out.is_empty());
    assert_eq!(prompts.borrow().as_slice(), &[("Password:".to_string(), true)]);
}

#[test]
fn test_pam_conv_callback_multi_message_and_non_interactive() {
    let prompts = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let msgs = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut holder = ConvHolder {
        conv: Box::new(ScriptedConv {
            answers: vec![b"old".to_vec(), b"new".to_vec()],
            seen_prompts: prompts.clone(),
            messages: msgs.clone(),
        }),
        interactive: true,
    };
    let (rc, out) = call_conv(
        &mut holder,
        &[
            (PAM_TEXT_INFO, "Password expired"),
            (PAM_PROMPT_ECHO_OFF, "Current password:"),
            (PAM_ERROR_MSG, "too short"),
            (PAM_PROMPT_ECHO_OFF, "New password:"),
        ],
    );
    assert_eq!(rc, PAM_SUCCESS);
    assert_eq!(out[1].as_deref(), Some(&b"old"[..]));
    assert_eq!(out[3].as_deref(), Some(&b"new"[..]));
    assert_eq!(msgs.borrow().len(), 2);
    assert!(msgs.borrow()[1].1, "PAM_ERROR_MSG must be flagged as error");

    // Autologin conversations must never prompt.
    let mut holder2 = ConvHolder {
        conv: Box::new(ScriptedConv {
            answers: vec![b"x".to_vec()],
            seen_prompts: prompts.clone(),
            messages: msgs.clone(),
        }),
        interactive: false,
    };
    let before = prompts.borrow().len();
    let (rc2, _) = call_conv(&mut holder2, &[(PAM_PROMPT_ECHO_OFF, "Password:")]);
    assert_eq!(rc2, PAM_CONV_ERR);
    assert_eq!(prompts.borrow().len(), before);
}

#[test]
fn test_auth_transaction_cancel_non_deadlocking_on_multi_prompt_pam() {
    let (ev_tx, ev_rx) = mpsc::channel();
    let (rep_tx, rep_rx) = mpsc::channel();
    let cancelled = Arc::new(AtomicBool::new(false));
    let cancel_worker = Arc::clone(&cancelled);

    // Simulate a multi-prompt PAM module (3 sequential prompts) that keeps calling recv()
    let join = std::thread::spawn(move || {
        for idx in 0..3 {
            let _ = ev_tx.send(ConvEvent::Prompt {
                text: format!("Prompt {idx}:"),
                secret: true,
            });
            match rep_rx.recv() {
                Ok(ConvReply::Response(_)) => continue,
                Ok(ConvReply::Cancel) => {
                    // Even if a stubborn PAM module ignores the first Cancel and tries
                    // a second prompt, dropping `replies` guarantees the next recv()
                    // returns `Err(Disconnected)` instead of deadlocking!
                    if !cancel_worker.load(Ordering::SeqCst) {
                        continue;
                    }
                    let _ = rep_rx.recv();
                    return;
                }
                Err(_) => return,
            }
        }
    });

    let mut tx = AuthTransaction::new(ev_rx, rep_tx, cancelled, join);
    assert!(matches!(
        tx.recv_event_timeout(Duration::from_secs(1)),
        Some(ConvEvent::Prompt { .. })
    ));
    let t0 = Instant::now();
    tx.cancel();
    assert!(
        t0.elapsed() < Duration::from_secs(1),
        "AuthTransaction::cancel deadlocked or took too long"
    );
}

#[test]
fn test_auth_transaction_cancel_detaches_slow_pam_worker() {
    let (_ev_tx, ev_rx) = mpsc::channel();
    let (rep_tx, _rep_rx) = mpsc::channel();
    let cancelled = Arc::new(AtomicBool::new(false));

    let join = std::thread::spawn(|| {
        // Simulate a wedged/slow PAM module (e.g. pam_faildelay or network LDAP timeout)
        std::thread::sleep(Duration::from_secs(5));
    });

    let tx = AuthTransaction::new(ev_rx, rep_tx, cancelled, join);
    let t0 = Instant::now();
    tx.cancel();
    assert!(
        t0.elapsed() < Duration::from_secs(1),
        "AuthTransaction::cancel blocked on slow PAM module"
    );
}
