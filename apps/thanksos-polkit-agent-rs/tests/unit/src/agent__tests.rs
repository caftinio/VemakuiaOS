// Tests moved from src/agent.rs (module `tests`). Compiled only in test builds.
use super::*;

#[test]
fn test_proc_start_time_nonzero() {
    let st = proc_start_time(std::process::id());
    assert!(st > 0);
}

#[test]
fn test_agent_queue_cancel_all() {
    let mut q = AgentQueue::new(-1, true);
    let (tx, _fut) = new_reply_pair();
    q.pending.push_back(AuthRequest {
        action_id: "io.github.thanksos.test".into(),
        message: "Test".into(),
        details: HashMap::new(),
        cookie: "c1".into(),
        identities: vec![],
        reply: Some(tx),
        owner_gen: 0,
    });
    assert_eq!(q.pending.len(), 1);
    q.cancel_all("shutdown");
    assert!(q.pending.is_empty());
}

#[test]
fn test_agent_queue_pending_cap() {
    let mut q = AgentQueue::new(-1, true);
    for i in 0..MAX_PENDING_REQUESTS {
        let (tx, _fut) = new_reply_pair();
        assert!(q
            .try_enqueue(AuthRequest {
                action_id: "io.github.thanksos.test".into(),
                message: "Test".into(),
                details: HashMap::new(),
                cookie: format!("c{i}"),
                identities: vec![],
                reply: Some(tx),
                owner_gen: 0,
            })
            .is_ok());
    }
    let (tx, _fut) = new_reply_pair();
    assert!(q
        .try_enqueue(AuthRequest {
            action_id: "io.github.thanksos.test".into(),
            message: "Overflow".into(),
            details: HashMap::new(),
            cookie: "overflow".into(),
            identities: vec![],
            reply: Some(tx),
            owner_gen: 0,
        })
        .is_err());
    assert_eq!(q.pending.len(), MAX_PENDING_REQUESTS);
}

fn req(cookie: &str) -> (AuthRequest, OneshotFuture) {
    let (tx, fut) = new_reply_pair();
    (
        AuthRequest {
            action_id: "io.github.thanksos.test".into(),
            message: "Test".into(),
            details: HashMap::new(),
            cookie: cookie.into(),
            identities: vec![],
            reply: Some(tx),
            owner_gen: 99,
        },
        fut,
    )
}

fn reply_of(fut: &OneshotFuture) -> Option<AuthReplyResult> {
    fut.inner.lock().unwrap().value.clone()
}

#[test]
fn test_owner_change_invalidates_queued_and_active_requests() {
    let mut fds = [-1i32; 2];
    // SAFETY: Fresh non-blocking pipe for this test.
    assert_eq!(
        unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC) },
        0
    );
    let mut q = AgentQueue::new(fds[1], false);
    q.authority_owner = Some(":1.5".into());
    q.registered = true;

    let (queued, queued_fut) = req("queued");
    q.try_enqueue(queued).unwrap();
    // The UI already took this one.
    let (active, active_fut) = req("active");
    q.try_enqueue(active).unwrap();
    let active = q.pending.pop_back().unwrap();
    assert_eq!(
        active.owner_gen, q.owner_gen,
        "stamped on accept, not by the caller"
    );
    assert!(q.is_live(&active));

    q.invalidate_owner("gone");
    assert!(q.pending.is_empty());
    assert!(matches!(reply_of(&queued_fut), Some(Err((true, _)))));
    assert!(
        reply_of(&active_fut).is_none(),
        "the loop cancels the open one"
    );
    assert!(
        !q.is_live(&active),
        "a request of the old owner is never completed"
    );
    assert_eq!(q.authority_owner, None);
    assert!(!q.registered);
    // The UI loop was woken.
    let mut b = [0u8; 8];
    // SAFETY: Reading from our own pipe into a stack buffer.
    assert!(unsafe { libc::read(fds[0], b.as_mut_ptr().cast(), b.len()) } > 0);
    // Without an owner, nobody may call in (outside test mode).
    assert!(!q.sender_allowed(Some(":1.5")));
    q.authority_owner = Some(":1.9".into());
    assert!(q.sender_allowed(Some(":1.9")));
    assert!(!q.sender_allowed(Some(":1.5")));
    assert!(!q.sender_allowed(None));

    // A cancel by cookie makes the request dead until the loop drains it.
    let (fresh, _f) = req("fresh");
    q.try_enqueue(fresh).unwrap();
    let fresh = q.pending.pop_front().unwrap();
    assert!(q.is_live(&fresh));
    q.cancelled.push("fresh".into());
    assert!(!q.is_live(&fresh));
    // Preview / mock requests have no reply and are always live.
    let mock = AuthRequest {
        reply: None,
        ..fresh
    };
    assert!(q.is_live(&mock));
    // SAFETY: Closing our own pipe.
    unsafe {
        libc::close(fds[0]);
        libc::close(fds[1]);
    }
}

#[test]
fn test_owner_signal_for_our_own_owner_is_not_a_reset() {
    let q = Arc::new(Mutex::new(AgentQueue::new(-1, false)));
    q.lock().unwrap().authority_owner = Some(":1.5".into());
    assert!(!owner_change_needs_reset(&q, ":1.5"));
    assert!(owner_change_needs_reset(&q, ":1.7"));
    assert!(owner_change_needs_reset(&q, ""));
    q.lock().unwrap().authority_owner = None;
    assert!(owner_change_needs_reset(&q, ":1.5"));
}

#[test]
fn test_refuses_real_system_bus_address_in_override() {
    assert!(is_real_system_bus_address("unix:path=/run/dbus/system_bus_socket"));
    assert!(is_real_system_bus_address("unix:path=/var/run/dbus/system_bus_socket"));
    assert!(is_real_system_bus_address("system"));
    assert!(!is_real_system_bus_address("unix:path=/tmp/thanksos-test-bus-123/bus"));
}
