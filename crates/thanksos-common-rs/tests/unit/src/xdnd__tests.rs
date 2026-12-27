// Tests moved from src/xdnd.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::IoSlice;
use x11rb::connection::{
    BufWithFds, DiscardMode, RawEventAndSeqNumber, ReplyOrError, RequestConnection,
    RequestKind, SequenceNumber,
};
use x11rb::cookie::{Cookie, CookieWithFds, VoidCookie};
use x11rb::errors::{ConnectionError, ParseError, ReplyOrIdError};
use x11rb::protocol::xproto::Setup;
use x11rb::protocol::Event;
use x11rb::utils::RawFdContainer;
use x11rb::x11_utils::{ExtensionInformation, TryParse, TryParseFd, X11Error};

/// Lightweight in-memory X11 connection mock capturing `SendEvent` (`ClientMessageEvent`),
/// `ChangeProperty`, and serving canned `GetProperty` replies so XDND v5 state machines can
/// be verified deterministically without an X server.
/// A `ChangeProperty` the mock saw: `(window, property, type, format, data)`.
type ChangedProp = (Window, Atom, Atom, u8, Vec<u8>);
/// A stored property value: `(type, format, data)`.
type PropValue = (Atom, u8, Vec<u8>);

struct MockConn {
    seq: RefCell<SequenceNumber>,
    sent_client_msgs: RefCell<Vec<(Window, ClientMessageEvent)>>,
    sent_selection_notifies: RefCell<Vec<SelectionNotifyEvent>>,
    changed_props: RefCell<Vec<ChangedProp>>,
    props: RefCell<HashMap<(Window, Atom), PropValue>>,
    reply_queue: RefCell<HashMap<SequenceNumber, Vec<u8>>>,
    selection_owners: RefCell<HashMap<Atom, Window>>,
}

impl MockConn {
    fn new() -> Self {
        Self {
            seq: RefCell::new(1),
            sent_client_msgs: RefCell::new(Vec::new()),
            sent_selection_notifies: RefCell::new(Vec::new()),
            changed_props: RefCell::new(Vec::new()),
            props: RefCell::new(HashMap::new()),
            reply_queue: RefCell::new(HashMap::new()),
            selection_owners: RefCell::new(HashMap::new()),
        }
    }

    fn set_prop(&self, win: Window, prop: Atom, ty: Atom, format: u8, data: Vec<u8>) {
        self.props.borrow_mut().insert((win, prop), (ty, format, data));
    }

    fn take_client_msgs(&self) -> Vec<(Window, ClientMessageEvent)> {
        std::mem::take(&mut *self.sent_client_msgs.borrow_mut())
    }

    fn take_selection_notifies(&self) -> Vec<SelectionNotifyEvent> {
        std::mem::take(&mut *self.sent_selection_notifies.borrow_mut())
    }

    fn flatten(bufs: &[IoSlice<'_>]) -> Vec<u8> {
        let mut out = Vec::new();
        for b in bufs {
            out.extend_from_slice(b);
        }
        out
    }

    fn build_get_property_reply(seq: u16, ty: Atom, format: u8, data: &[u8]) -> Vec<u8> {
        let pad = (4 - (data.len() % 4)) % 4;
        let len_words = ((data.len() + pad) / 4) as u32;
        let value_len = match format {
            8 => data.len() as u32,
            16 => (data.len() / 2) as u32,
            32 => (data.len() / 4) as u32,
            _ => 0,
        };
        let mut rep = Vec::with_capacity(32 + data.len() + pad);
        rep.push(1); // Reply
        rep.push(format);
        rep.extend_from_slice(&seq.to_ne_bytes());
        rep.extend_from_slice(&len_words.to_ne_bytes());
        rep.extend_from_slice(&ty.to_ne_bytes());
        rep.extend_from_slice(&0u32.to_ne_bytes()); // bytes_after
        rep.extend_from_slice(&value_len.to_ne_bytes());
        rep.extend_from_slice(&[0u8; 12]);
        rep.extend_from_slice(data);
        rep.extend(std::iter::repeat_n(0u8, pad));
        rep
    }

    fn build_get_selection_owner_reply(seq: u16, owner: Window) -> Vec<u8> {
        let mut rep = Vec::with_capacity(32);
        rep.push(1);
        rep.push(0);
        rep.extend_from_slice(&seq.to_ne_bytes());
        rep.extend_from_slice(&0u32.to_ne_bytes());
        rep.extend_from_slice(&owner.to_ne_bytes());
        rep.extend_from_slice(&[0u8; 20]);
        rep
    }

    fn record_void_req(&self, raw: &[u8]) {
        if raw.len() < 4 {
            return;
        }
        match raw[0] {
            // ChangeProperty (opcode 18)
            18 if raw.len() >= 24 => {
                let win = u32::from_ne_bytes(raw[4..8].try_into().unwrap());
                let prop = u32::from_ne_bytes(raw[8..12].try_into().unwrap());
                let ty = u32::from_ne_bytes(raw[12..16].try_into().unwrap());
                let format = raw[16];
                let data_len = u32::from_ne_bytes(raw[20..24].try_into().unwrap()) as usize;
                let byte_len = match format {
                    8 => data_len,
                    16 => data_len * 2,
                    32 => data_len * 4,
                    _ => 0,
                };
                let data = raw[24..raw.len().min(24 + byte_len)].to_vec();
                self.props.borrow_mut().insert((win, prop), (ty, format, data.clone()));
                self.changed_props
                    .borrow_mut()
                    .push((win, prop, ty, format, data));
            }
            // DeleteProperty (opcode 19)
            19 if raw.len() >= 12 => {
                let win = u32::from_ne_bytes(raw[4..8].try_into().unwrap());
                let prop = u32::from_ne_bytes(raw[8..12].try_into().unwrap());
                self.props.borrow_mut().remove(&(win, prop));
            }
            // SetSelectionOwner (opcode 22)
            22 if raw.len() >= 16 => {
                let owner = u32::from_ne_bytes(raw[4..8].try_into().unwrap());
                let sel = u32::from_ne_bytes(raw[8..12].try_into().unwrap());
                self.selection_owners.borrow_mut().insert(sel, owner);
            }
            // SendEvent (opcode 25)
            25 if raw.len() >= 44 => {
                let dest = u32::from_ne_bytes(raw[4..8].try_into().unwrap());
                let ev_bytes = &raw[12..44];
                let resp_type = ev_bytes[0] & 0x7f;
                if resp_type == x11rb::protocol::xproto::CLIENT_MESSAGE_EVENT {
                    if let Ok((cm, _)) = ClientMessageEvent::try_parse(ev_bytes) {
                        self.sent_client_msgs.borrow_mut().push((dest, cm));
                    }
                } else if resp_type == x11rb::protocol::xproto::SELECTION_NOTIFY_EVENT {
                    if let Ok((sn, _)) = SelectionNotifyEvent::try_parse(ev_bytes) {
                        self.sent_selection_notifies.borrow_mut().push(sn);
                    }
                }
            }
            _ => {}
        }
    }
}

impl RequestConnection for MockConn {
    type Buf = Vec<u8>;

    fn send_request_with_reply<R: TryParse>(
        &self,
        bufs: &[IoSlice<'_>],
        _fds: Vec<RawFdContainer>,
    ) -> Result<Cookie<'_, Self, R>, ConnectionError> {
        let mut seq_ref = self.seq.borrow_mut();
        let seq = *seq_ref;
        *seq_ref += 1;
        drop(seq_ref);

        let raw = Self::flatten(bufs);
        if !raw.is_empty() {
            match raw[0] {
                // GetProperty (opcode 20)
                20 if raw.len() >= 24 => {
                    let delete = raw[1] != 0;
                    let win = u32::from_ne_bytes(raw[4..8].try_into().unwrap());
                    let prop = u32::from_ne_bytes(raw[8..12].try_into().unwrap());
                    let entry = if delete {
                        self.props.borrow_mut().remove(&(win, prop))
                    } else {
                        self.props.borrow().get(&(win, prop)).cloned()
                    };
                    let rep = match entry {
                        Some((ty, fmt, data)) => {
                            Self::build_get_property_reply(seq as u16, ty, fmt, &data)
                        }
                        None => Self::build_get_property_reply(seq as u16, 0, 0, &[]),
                    };
                    self.reply_queue.borrow_mut().insert(seq, rep);
                }
                // GetSelectionOwner (opcode 23)
                23 if raw.len() >= 8 => {
                    let sel = u32::from_ne_bytes(raw[4..8].try_into().unwrap());
                    let owner = *self.selection_owners.borrow().get(&sel).unwrap_or(&0);
                    let rep = Self::build_get_selection_owner_reply(seq as u16, owner);
                    self.reply_queue.borrow_mut().insert(seq, rep);
                }
                _ => {}
            }
        }
        Ok(Cookie::new(self, seq))
    }

    fn send_request_with_reply_with_fds<R: TryParseFd>(
        &self,
        _bufs: &[IoSlice<'_>],
        _fds: Vec<RawFdContainer>,
    ) -> Result<CookieWithFds<'_, Self, R>, ConnectionError> {
        Err(ConnectionError::UnsupportedExtension)
    }

    fn send_request_without_reply(
        &self,
        bufs: &[IoSlice<'_>],
        _fds: Vec<RawFdContainer>,
    ) -> Result<VoidCookie<'_, Self>, ConnectionError> {
        let mut seq_ref = self.seq.borrow_mut();
        let seq = *seq_ref;
        *seq_ref += 1;
        drop(seq_ref);

        let raw = Self::flatten(bufs);
        self.record_void_req(&raw);
        Ok(VoidCookie::new(self, seq))
    }

    fn discard_reply(&self, sequence: SequenceNumber, _kind: RequestKind, _mode: DiscardMode) {
        self.reply_queue.borrow_mut().remove(&sequence);
    }

    fn prefetch_extension_information(
        &self,
        _extension_name: &'static str,
    ) -> Result<(), ConnectionError> {
        Ok(())
    }

    fn extension_information(
        &self,
        _extension_name: &'static str,
    ) -> Result<Option<ExtensionInformation>, ConnectionError> {
        Ok(None)
    }

    fn wait_for_reply_or_raw_error(
        &self,
        sequence: SequenceNumber,
    ) -> Result<ReplyOrError<Self::Buf>, ConnectionError> {
        self.reply_queue
            .borrow_mut()
            .remove(&sequence)
            .map(ReplyOrError::Reply)
            .ok_or(ConnectionError::UnsupportedExtension)
    }

    fn wait_for_reply(
        &self,
        sequence: SequenceNumber,
    ) -> Result<Option<Self::Buf>, ConnectionError> {
        Ok(self.reply_queue.borrow_mut().remove(&sequence))
    }

    fn wait_for_reply_with_fds_raw(
        &self,
        _sequence: SequenceNumber,
    ) -> Result<ReplyOrError<BufWithFds<Self::Buf>, Self::Buf>, ConnectionError> {
        Err(ConnectionError::UnsupportedExtension)
    }

    fn check_for_raw_error(
        &self,
        _sequence: SequenceNumber,
    ) -> Result<Option<Self::Buf>, ConnectionError> {
        Ok(None)
    }

    fn prefetch_maximum_request_bytes(&self) {}

    fn maximum_request_bytes(&self) -> usize {
        65536
    }

    fn parse_error(&self, _error: &[u8]) -> Result<X11Error, ParseError> {
        Err(ParseError::InvalidValue)
    }

    fn parse_event(&self, _event: &[u8]) -> Result<Event, ParseError> {
        Err(ParseError::InvalidValue)
    }
}

impl Connection for MockConn {
    fn wait_for_raw_event_with_sequence(
        &self,
    ) -> Result<RawEventAndSeqNumber<Self::Buf>, ConnectionError> {
        Err(ConnectionError::UnsupportedExtension)
    }

    fn poll_for_raw_event_with_sequence(
        &self,
    ) -> Result<Option<RawEventAndSeqNumber<Self::Buf>>, ConnectionError> {
        Ok(None)
    }

    fn flush(&self) -> Result<(), ConnectionError> {
        Ok(())
    }

    fn setup(&self) -> &Setup {
        unimplemented!("setup() not used in MockConn tests")
    }

    fn generate_id(&self) -> Result<u32, ReplyOrIdError> {
        Ok(1)
    }
}

fn make_test_source() -> XdndSource {
    XdndSource {
        xdnd_aware: 100,
        xdnd_proxy: 101,
        xdnd_enter: 102,
        xdnd_position: 103,
        xdnd_status: 104,
        xdnd_leave: 105,
        xdnd_drop: 106,
        xdnd_finished: 107,
        xdnd_selection: 108,
        xdnd_action_copy: 109,
        xdnd_action_move: 110,
        xdnd_action_link: 111,
        xdnd_action_list: 112,
        xdnd_type_list: 113,
        text_uri_list: 114,
        gnome_copied_files: 115,
        text_plain_utf8: 116,
        text_plain: 117,
        utf8_string: 118,
        targets_atom: 119,
        multiple_atom: 120,
        active: false,
        uri_payload: Vec::new(),
        gnome_payload: Vec::new(),
        plain_payload: Vec::new(),
        ignore_wins: Vec::new(),
        current_target: None,
        current_proxy: None,
        current_version: XDND_VERSION,
        target_accepts: false,
        waiting_finish: false,
        waiting_for_status: false,
        status_wait_since: None,
        pending_pos: None,
        no_more_pos_rect: None,
        accepted_action: 0,
        pending_drop: None,
    }
}

fn make_test_target() -> XdndTarget {
    XdndTarget {
        xdnd_aware: 100,
        xdnd_enter: 102,
        xdnd_position: 103,
        xdnd_status: 104,
        xdnd_leave: 105,
        xdnd_drop: 106,
        xdnd_finished: 107,
        xdnd_selection: 108,
        xdnd_action_copy: 109,
        xdnd_action_move: 110,
        xdnd_type_list: 113,
        text_uri_list: 114,
        gnome_copied_files: 115,
        incr_atom: 121,
        xfer_prop: 122,
        source: None,
        accepts_uri_list: false,
        accepted_type: None,
        negotiated_action: 109,
        version: XDND_VERSION,
        incr_active: false,
        incr_prop: x11rb::NONE,
        incr_target: x11rb::NONE,
        incr_source: None,
        incr_buf: Vec::new(),
    }
}

#[test]
fn test_parse_uri_list_utf8_percent_decoding_and_comments() {
    let raw = concat!(
        "# comment line\r\n",
        "file:///tmp/my%20file%20%251.txt\r\n",
        "file://localhost/home/user/%D0%9F%D1%80%D0%B8%D0%B2%D1%96%D1%82%20%D1%81%D0%B2%D1%96%D1%82.png\n",
        "https://example.com/ignored.html\r\n",
        "file://remote-host/share/skip.txt\r\n",
        "\r\n",
        "file:///var/data/literal%ZZbad.bin\n"
    );
    let paths = parse_uri_list(raw);
    assert_eq!(paths.len(), 3);
    assert_eq!(paths[0], PathBuf::from("/tmp/my file %1.txt"));
    assert_eq!(paths[1], PathBuf::from("/home/user/Привіт світ.png"));
    assert_eq!(paths[2], PathBuf::from("/var/data/literal%ZZbad.bin"));
}

#[test]
fn test_parse_uri_list_rejects_percent_encoded_nul() {
    let raw = "file:///tmp/safe.txt\r\nfile:///tmp/bad%00name.txt\r\nfile:///tmp/ok2.txt\r\n";
    let paths = parse_uri_list(raw);
    assert_eq!(
        paths,
        vec![PathBuf::from("/tmp/safe.txt"), PathBuf::from("/tmp/ok2.txt")]
    );
}

#[test]
fn test_gnome_copied_files_format_and_parse() {
    let input = vec![
        PathBuf::from("/tmp/my file.png"),
        PathBuf::from("/home/user/Привіт.jpg"),
    ];
    let formatted = format_gnome_copied_files(&input);
    assert!(formatted.starts_with("copy\nfile://"));
    assert!(!formatted.contains('\r'));
    assert_eq!(
        formatted,
        "copy\nfile:///tmp/my%20file.png\nfile:///home/user/%D0%9F%D1%80%D0%B8%D0%B2%D1%96%D1%82.jpg"
    );
    assert_eq!(parse_gnome_copied_files(&formatted), input);

    // Also strip leading "cut" header cleanly
    let cut = "cut\nfile:///tmp/a%20b.txt\nfile:///tmp/c.txt\n";
    assert_eq!(
        parse_gnome_copied_files(cut),
        vec![PathBuf::from("/tmp/a b.txt"), PathBuf::from("/tmp/c.txt")]
    );
}

#[test]
fn test_xdnd_position_flow_control_queues_and_flushes_on_status() {
    let conn = MockConn::new();
    let mut src = make_test_source();
    let source_win: Window = 500;
    let target_win: Window = 900;

    src.begin(
        &conn,
        source_win,
        &[PathBuf::from("/tmp/photo.png")],
        vec![source_win],
        1234,
    );
    src.current_target = Some(target_win);
    src.current_proxy = Some(target_win);

    // First motion sends XdndPosition and enters waiting_for_status.
    src.dispatch_or_queue_position(&conn, source_win, 100, 200, 10, src.xdnd_action_copy);
    let msgs = conn.take_client_msgs();
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].1.type_, src.xdnd_position);
    assert_eq!(msgs[0].1.data.as_data32()[2], pack_coords(100, 200));
    assert!(src.waiting_for_status);

    // Rapid follow-up motions while waiting_for_status MUST NOT flood Chromium;
    // only the latest coalesced position is retained in pending_pos.
    src.dispatch_or_queue_position(&conn, source_win, 110, 210, 11, src.xdnd_action_copy);
    src.dispatch_or_queue_position(&conn, source_win, 125, 225, 12, src.xdnd_action_move);
    assert!(
        conn.take_client_msgs().is_empty(),
        "must not send XdndPosition before XdndStatus arrives"
    );
    assert_eq!(
        src.pending_pos,
        Some((125, 225, 12, src.xdnd_action_move))
    );

    // Once XdndStatus arrives (accept=1, wants_pos=1), coalesced pending_pos flushes once.
    let status = ClientMessageEvent::new(
        32,
        source_win,
        src.xdnd_status,
        [target_win, 0x3, 0, 0, src.xdnd_action_copy],
    );
    assert!(src.handle_client_message_with_conn(&conn, source_win, &status));
    assert!(src.target_accepts());
    assert_eq!(src.accepted_action(), src.xdnd_action_copy);
    assert!(src.waiting_for_status);
    assert!(src.pending_pos.is_none());

    let flushed = conn.take_client_msgs();
    assert_eq!(flushed.len(), 1);
    assert_eq!(flushed[0].1.type_, src.xdnd_position);
    assert_eq!(flushed[0].1.data.as_data32()[2], pack_coords(125, 225));
    assert_eq!(flushed[0].1.data.as_data32()[4], src.xdnd_action_move);

    // XdndStatus with wants_pos=0 and a non-empty rect suppresses redundant motion inside rect.
    let status_rect = ClientMessageEvent::new(
        32,
        source_win,
        src.xdnd_status,
        [
            target_win,
            0x1, // accept=1, wants_pos=0
            pack_coords(100, 200),
            pack_coords(50, 50),
            src.xdnd_action_copy,
        ],
    );
    assert!(src.handle_client_message_with_conn(&conn, source_win, &status_rect));
    assert!(!src.waiting_for_status);
    assert_eq!(src.no_more_pos_rect, Some((100, 200, 50, 50)));

    src.dispatch_or_queue_position(&conn, source_win, 120, 220, 13, src.xdnd_action_copy);
    assert!(conn.take_client_msgs().is_empty());

    // Moving outside no_more_pos_rect resumes sending XdndPosition.
    src.dispatch_or_queue_position(&conn, source_win, 200, 300, 14, src.xdnd_action_copy);
    let resumed = conn.take_client_msgs();
    assert_eq!(resumed.len(), 1);
    assert_eq!(resumed[0].1.type_, src.xdnd_position);
}

#[test]
fn test_finish_drop_defers_while_waiting_for_status_and_dispatches_on_accept() {
    let conn = MockConn::new();
    let mut src = make_test_source();
    let source_win: Window = 500;
    let target_win: Window = 900;

    src.begin(
        &conn,
        source_win,
        &[PathBuf::from("/tmp/doc.pdf")],
        vec![source_win],
        42,
    );
    src.current_target = Some(target_win);
    src.current_proxy = Some(target_win);
    src.dispatch_or_queue_position(&conn, source_win, 300, 300, 50, src.xdnd_action_copy);
    let _ = conn.take_client_msgs();

    // User releases mouse before target replied XdndStatus -> defer via pending_drop!
    assert!(src.finish_drop(&conn, source_win, 55));
    assert!(!src.is_active());
    assert!(src.has_pending_drop());
    assert!(!src.is_waiting_finish());
    assert!(
        conn.take_client_msgs().is_empty(),
        "must wait for XdndStatus before sending XdndDrop"
    );

    // Target replies XdndStatus(accept=1) -> immediately dispatches XdndDrop!
    let status = ClientMessageEvent::new(
        32,
        source_win,
        src.xdnd_status,
        [target_win, 0x3, 0, 0, src.xdnd_action_copy],
    );
    assert!(src.handle_client_message_with_conn(&conn, source_win, &status));
    assert!(!src.has_pending_drop());
    assert!(src.is_waiting_finish());

    let msgs = conn.take_client_msgs();
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].0, target_win);
    assert_eq!(msgs[0].1.type_, src.xdnd_drop);
    assert_eq!(msgs[0].1.data.as_data32()[0], source_win);
    assert_eq!(msgs[0].1.data.as_data32()[2], 55);
}

#[test]
fn test_poll_pending_drop_expires_after_timeout_with_leave() {
    let conn = MockConn::new();
    let mut src = make_test_source();
    let source_win: Window = 500;
    let target_win: Window = 900;

    src.current_target = Some(target_win);
    src.current_proxy = Some(target_win);
    src.pending_drop = Some((
        source_win,
        77,
        Instant::now() - Duration::from_millis(300),
    ));

    assert!(src.poll_pending_drop(&conn));
    assert!(!src.has_pending_drop());
    assert_eq!(src.current_target(), None);

    let msgs = conn.take_client_msgs();
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].1.type_, src.xdnd_leave);
}

#[test]
fn test_cancel_while_waiting_finish_does_not_send_spurious_leave() {
    let conn = MockConn::new();
    let mut src = make_test_source();
    let source_win: Window = 500;
    let target_win: Window = 900;

    src.begin(
        &conn,
        source_win,
        &[PathBuf::from("/tmp/img.png")],
        vec![source_win],
        99,
    );
    src.current_target = Some(target_win);
    src.current_proxy = Some(target_win);
    src.target_accepts = true;

    assert!(src.finish_drop(&conn, source_win, 100));
    assert!(src.is_waiting_finish());
    let drop_msgs = conn.take_client_msgs();
    assert_eq!(drop_msgs.len(), 1);
    assert_eq!(drop_msgs[0].1.type_, src.xdnd_drop);

    // Calling cancel() while waiting_finish MUST NOT send XdndLeave!
    src.cancel(&conn, source_win);
    assert!(
        conn.take_client_msgs().is_empty(),
        "cancel() while waiting_finish must never emit spurious XdndLeave"
    );
    assert!(src.is_waiting_finish());

    // XdndFinished completes and clears state cleanly.
    let fin = ClientMessageEvent::new(
        32,
        source_win,
        src.xdnd_finished,
        [target_win, 1, src.xdnd_action_copy, 0, 0],
    );
    assert!(src.handle_client_message_with_conn(&conn, source_win, &fin));
    assert!(!src.is_waiting_finish());
    assert_eq!(src.current_target(), None);
}

#[test]
fn test_selection_request_serves_gnome_and_multiple() {
    let conn = MockConn::new();
    let mut src = make_test_source();
    let source_win: Window = 500;
    let req_win: Window = 901;

    src.begin(
        &conn,
        source_win,
        &[PathBuf::from("/tmp/a b.txt")],
        vec![source_win],
        10,
    );

    // Request x-special/gnome-copied-files directly
    let req = SelectionRequestEvent {
        response_type: x11rb::protocol::xproto::SELECTION_REQUEST_EVENT,
        sequence: 0,
        time: 10,
        owner: source_win,
        requestor: req_win,
        selection: src.xdnd_selection,
        target: src.gnome_copied_files,
        property: 200,
    };
    assert!(src.handle_selection_request(&conn, &req));
    let notifies = conn.take_selection_notifies();
    assert_eq!(notifies.len(), 1);
    assert_eq!(notifies[0].property, 200);
    let (_, _, gnome_bytes) = conn.props.borrow().get(&(req_win, 200)).unwrap().clone();
    assert_eq!(gnome_bytes, b"copy\nfile:///tmp/a%20b.txt");

    // Request ICCCM MULTIPLE with [text/uri-list -> 201, unsupported -> 202]
    let mut pair_bytes = Vec::new();
    for atom in [src.text_uri_list, 201u32, 9999u32, 202u32] {
        pair_bytes.extend_from_slice(&atom.to_ne_bytes());
    }
    conn.set_prop(req_win, 205, u32::from(AtomEnum::ATOM), 32, pair_bytes);
    let multi_req = SelectionRequestEvent {
        response_type: x11rb::protocol::xproto::SELECTION_REQUEST_EVENT,
        sequence: 0,
        time: 11,
        owner: source_win,
        requestor: req_win,
        selection: src.xdnd_selection,
        target: src.multiple_atom,
        property: 205,
    };
    assert!(src.handle_selection_request(&conn, &multi_req));
    let notifies = conn.take_selection_notifies();
    assert_eq!(notifies.len(), 1);
    assert_eq!(notifies[0].property, 205);

    let (_, _, uri_bytes) = conn.props.borrow().get(&(req_win, 201)).unwrap().clone();
    assert_eq!(uri_bytes, b"file:///tmp/a%20b.txt\r\n");

    // Unsupported pair must have its property atom zeroed to NONE in property 205.
    let (_, _, updated_pairs) = conn.props.borrow().get(&(req_win, 205)).unwrap().clone();
    let atoms: Vec<u32> = updated_pairs
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| u32::from_ne_bytes(*c))
        .collect();
    assert_eq!(atoms, vec![src.text_uri_list, 201, 9999, x11rb::NONE]);
}

#[test]
fn test_xdnd_target_status_flags_action_negotiation_and_gnome_fallback() {
    let conn = MockConn::new();
    let mut target = make_test_target();
    let win: Window = 700;
    let src_win: Window = 800;

    // 1. Source offers only unsupported types -> XdndStatus flags must be 0x2 (wants_pos=1, accept=0)
    let enter_bad = ClientMessageEvent::new(32, win, target.xdnd_enter, [src_win, 5 << 24, 999, 0, 0]);
    assert_eq!(target.handle_client_message(&conn, win, &enter_bad), XdndEvent::None);

    let pos_bad = ClientMessageEvent::new(
        32,
        win,
        target.xdnd_position,
        [src_win, 0, pack_coords(50, 60), 1, target.xdnd_action_copy],
    );
    assert_eq!(
        target.handle_client_message(&conn, win, &pos_bad),
        XdndEvent::Hover {
            root_x: 50,
            root_y: 60
        }
    );
    let msgs = conn.take_client_msgs();
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].1.type_, target.xdnd_status);
    assert_eq!(msgs[0].1.data.as_data32()[1], 0x2);
    assert_eq!(msgs[0].1.data.as_data32()[4], 0);

    // 2. Source offers x-special/gnome-copied-files in XdndTypeList (no text/uri-list) + Move action
    let mut type_list = Vec::new();
    for a in [999u32, target.gnome_copied_files] {
        type_list.extend_from_slice(&a.to_ne_bytes());
    }
    conn.set_prop(src_win, target.xdnd_type_list, u32::from(AtomEnum::ATOM), 32, type_list);

    let enter_gnome = ClientMessageEvent::new(
        32,
        win,
        target.xdnd_enter,
        [src_win, (5 << 24) | 1, 999, 0, 0],
    );
    assert_eq!(target.handle_client_message(&conn, win, &enter_gnome), XdndEvent::None);

    let pos_move = ClientMessageEvent::new(
        32,
        win,
        target.xdnd_position,
        [src_win, 0, pack_coords(80, 90), 2, target.xdnd_action_move],
    );
    assert_eq!(
        target.handle_client_message(&conn, win, &pos_move),
        XdndEvent::Hover {
            root_x: 80,
            root_y: 90
        }
    );
    let msgs = conn.take_client_msgs();
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].1.data.as_data32()[1], 0x3);
    assert_eq!(msgs[0].1.data.as_data32()[4], target.xdnd_action_move);

    // 3. Deliver INCR payload across two chunks + terminating empty chunk
    let incr_size = 100u32.to_ne_bytes().to_vec();
    conn.set_prop(win, target.xfer_prop, target.incr_atom, 32, incr_size);
    let sn = SelectionNotifyEvent {
        response_type: x11rb::protocol::xproto::SELECTION_NOTIFY_EVENT,
        sequence: 0,
        time: 2,
        requestor: win,
        selection: target.xdnd_selection,
        target: target.gnome_copied_files,
        property: target.xfer_prop,
    };
    assert!(target.handle_selection_notify(&conn, win, &sn).is_none());
    assert!(target.is_incr_active());

    let pn = PropertyNotifyEvent {
        response_type: x11rb::protocol::xproto::PROPERTY_NOTIFY_EVENT,
        sequence: 0,
        window: win,
        atom: target.xfer_prop,
        time: 3,
        state: Property::NEW_VALUE,
    };
    conn.set_prop(
        win,
        target.xfer_prop,
        target.gnome_copied_files,
        8,
        b"cut\nfile:///tmp/part1".to_vec(),
    );
    assert!(target.handle_property_notify(&conn, win, &pn).is_none());

    conn.set_prop(
        win,
        target.xfer_prop,
        target.gnome_copied_files,
        8,
        b".txt\nfile:///tmp/part2.txt".to_vec(),
    );
    assert!(target.handle_property_notify(&conn, win, &pn).is_none());

    // Empty chunk completes INCR transfer and echoes XdndActionMove in XdndFinished
    conn.set_prop(win, target.xfer_prop, target.gnome_copied_files, 8, Vec::new());
    let dropped = target
        .handle_property_notify(&conn, win, &pn)
        .expect("INCR drop must complete on zero-length chunk");
    assert_eq!(
        dropped,
        vec![
            PathBuf::from("/tmp/part1.txt"),
            PathBuf::from("/tmp/part2.txt"),
        ]
    );
    assert!(!target.is_incr_active());
    let fin = conn.take_client_msgs();
    assert_eq!(fin.len(), 1);
    assert_eq!(fin[0].1.type_, target.xdnd_finished);
    assert_eq!(fin[0].1.data.as_data32()[1], 1);
    assert_eq!(fin[0].1.data.as_data32()[2], target.xdnd_action_move);
}
