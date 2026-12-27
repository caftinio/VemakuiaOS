//! Pure-Rust semantic widget accessibility tree, AT-SPI2 role/state mapping,
//! tree diffing, and speech-friendly node narration.
//!
//! Custom-drawn ThanksOS apps can construct an [`A11yTree`] directly alongside
//! their `HitRect` vector in a few lines of code (only when
//! [`crate::a11y::is_a11y_active()`] is `true`).

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign, Not, Sub, SubAssign};

/// Semantic widget role mapped to official AT-SPI2 `AtspiRole` numeric IDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum A11yRole {
    Application,
    Frame,
    Panel,
    Heading,
    Label,
    Button,
    ToggleButton,
    CheckBox,
    RadioButton,
    TextField,
    PasswordText,
    ComboBox,
    List,
    ListItem,
    Menu,
    MenuItem,
    PageTabList,
    PageTab,
    Slider,
    ProgressBar,
    Alert,
    Dialog,
    StatusBar,
    ToolBar,
    Separator,
}

impl A11yRole {
    pub const ALL: [Self; 25] = [
        Self::Application,
        Self::Frame,
        Self::Panel,
        Self::Heading,
        Self::Label,
        Self::Button,
        Self::ToggleButton,
        Self::CheckBox,
        Self::RadioButton,
        Self::TextField,
        Self::PasswordText,
        Self::ComboBox,
        Self::List,
        Self::ListItem,
        Self::Menu,
        Self::MenuItem,
        Self::PageTabList,
        Self::PageTab,
        Self::Slider,
        Self::ProgressBar,
        Self::Alert,
        Self::Dialog,
        Self::StatusBar,
        Self::ToolBar,
        Self::Separator,
    ];

    /// Official AT-SPI2 `AtspiRole` integer ID from `atspi-constants.h`.
    pub const fn atspi_role_id(self) -> u32 {
        match self {
            Self::Alert => 2,
            Self::CheckBox => 7,
            Self::ComboBox => 11,
            Self::Dialog => 16,
            Self::Frame => 23,
            Self::Label => 29,
            Self::List => 31,
            Self::ListItem => 32,
            Self::Menu => 33,
            Self::MenuItem => 35,
            Self::PageTab => 37,
            Self::PageTabList => 38,
            Self::Panel => 39,
            Self::PasswordText => 40,
            Self::ProgressBar => 42,
            Self::Button => 43,
            Self::RadioButton => 44,
            Self::Separator => 50,
            Self::Slider => 51,
            Self::StatusBar => 54,
            Self::ToggleButton => 62,
            Self::ToolBar => 63,
            Self::Application => 75,
            Self::TextField => 79,
            Self::Heading => 83,
        }
    }

    /// Canonical AT-SPI2 role name returned by `GetRoleName`.
    pub const fn atspi_role_name(self) -> &'static str {
        match self {
            Self::Application => "application",
            Self::Frame => "frame",
            Self::Panel => "panel",
            Self::Heading => "heading",
            Self::Label => "label",
            Self::Button => "push button",
            Self::ToggleButton => "toggle button",
            Self::CheckBox => "check box",
            Self::RadioButton => "radio button",
            Self::TextField => "entry",
            Self::PasswordText => "password text",
            Self::ComboBox => "combo box",
            Self::List => "list",
            Self::ListItem => "list item",
            Self::Menu => "menu",
            Self::MenuItem => "menu item",
            Self::PageTabList => "page tab list",
            Self::PageTab => "page tab",
            Self::Slider => "slider",
            Self::ProgressBar => "progress bar",
            Self::Alert => "alert",
            Self::Dialog => "dialog",
            Self::StatusBar => "status bar",
            Self::ToolBar => "tool bar",
            Self::Separator => "separator",
        }
    }

    /// Concise natural role phrase used by [`describe_for_speech`].
    pub const fn speech_name(self) -> &'static str {
        match self {
            Self::Application => "application",
            Self::Frame => "frame",
            Self::Panel => "panel",
            Self::Heading => "heading",
            Self::Label => "label",
            Self::Button => "button",
            Self::ToggleButton => "toggle button",
            Self::CheckBox => "check box",
            Self::RadioButton => "radio button",
            Self::TextField => "text field",
            Self::PasswordText => "password text",
            Self::ComboBox => "combo box",
            Self::List => "list",
            Self::ListItem => "list item",
            Self::Menu => "menu",
            Self::MenuItem => "menu item",
            Self::PageTabList => "tab list",
            Self::PageTab => "page tab",
            Self::Slider => "slider",
            Self::ProgressBar => "progress bar",
            Self::Alert => "alert",
            Self::Dialog => "dialog",
            Self::StatusBar => "status bar",
            Self::ToolBar => "tool bar",
            Self::Separator => "separator",
        }
    }

    pub const fn is_interactive(self) -> bool {
        matches!(
            self,
            Self::Button
                | Self::ToggleButton
                | Self::CheckBox
                | Self::RadioButton
                | Self::TextField
                | Self::PasswordText
                | Self::ComboBox
                | Self::ListItem
                | Self::MenuItem
                | Self::PageTab
                | Self::Slider
        )
    }

    pub const fn is_checkable(self) -> bool {
        matches!(self, Self::CheckBox | Self::RadioButton | Self::ToggleButton)
    }

    pub const fn supports_value(self) -> bool {
        matches!(self, Self::Slider | Self::ProgressBar)
    }
}

/// Individual accessibility state flags corresponding to `AtspiStateType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum A11yStateFlag {
    Enabled,
    Sensitive,
    Showing,
    Visible,
    Focusable,
    Focused,
    Checked,
    Selected,
    Expanded,
    Active,
    Modal,
    Editable,
    Required,
    Invalid,
}

impl A11yStateFlag {
    pub const ALL: [Self; 14] = [
        Self::Enabled,
        Self::Sensitive,
        Self::Showing,
        Self::Visible,
        Self::Focusable,
        Self::Focused,
        Self::Checked,
        Self::Selected,
        Self::Expanded,
        Self::Active,
        Self::Modal,
        Self::Editable,
        Self::Required,
        Self::Invalid,
    ];

    /// Bit index in AT-SPI2 `AtspiStateType` (`atspi-constants.h`).
    pub const fn atspi_state_bit(self) -> u32 {
        match self {
            Self::Active => 1,
            Self::Checked => 4,
            Self::Editable => 7,
            Self::Enabled => 8,
            Self::Expanded => 10,
            Self::Focusable => 11,
            Self::Focused => 12,
            Self::Modal => 16,
            Self::Selected => 23,
            Self::Sensitive => 24,
            Self::Showing => 25,
            Self::Visible => 30,
            Self::Required => 33,
            Self::Invalid => 36, // ATSPI_STATE_INVALID_ENTRY
        }
    }

    /// AT-SPI2 signal detail name (`object:state-changed:<detail>`).
    pub const fn atspi_name(self) -> &'static str {
        match self {
            Self::Enabled => "enabled",
            Self::Sensitive => "sensitive",
            Self::Showing => "showing",
            Self::Visible => "visible",
            Self::Focusable => "focusable",
            Self::Focused => "focused",
            Self::Checked => "checked",
            Self::Selected => "selected",
            Self::Expanded => "expanded",
            Self::Active => "active",
            Self::Modal => "modal",
            Self::Editable => "editable",
            Self::Required => "required",
            Self::Invalid => "invalid-entry",
        }
    }

    pub const fn mask(self) -> A11yState {
        match self {
            Self::Enabled => A11yState::ENABLED,
            Self::Sensitive => A11yState::SENSITIVE,
            Self::Showing => A11yState::SHOWING,
            Self::Visible => A11yState::VISIBLE,
            Self::Focusable => A11yState::FOCUSABLE,
            Self::Focused => A11yState::FOCUSED,
            Self::Checked => A11yState::CHECKED,
            Self::Selected => A11yState::SELECTED,
            Self::Expanded => A11yState::EXPANDED,
            Self::Active => A11yState::ACTIVE,
            Self::Modal => A11yState::MODAL,
            Self::Editable => A11yState::EDITABLE,
            Self::Required => A11yState::REQUIRED,
            Self::Invalid => A11yState::INVALID,
        }
    }
}

/// Compact bitset of semantic accessibility states.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct A11yState(u32);

impl A11yState {
    pub const NONE: Self = Self(0);
    pub const ENABLED: Self = Self(1 << 0);
    pub const SENSITIVE: Self = Self(1 << 1);
    pub const SHOWING: Self = Self(1 << 2);
    pub const VISIBLE: Self = Self(1 << 3);
    pub const FOCUSABLE: Self = Self(1 << 4);
    pub const FOCUSED: Self = Self(1 << 5);
    pub const CHECKED: Self = Self(1 << 6);
    pub const SELECTED: Self = Self(1 << 7);
    pub const EXPANDED: Self = Self(1 << 8);
    pub const ACTIVE: Self = Self(1 << 9);
    pub const MODAL: Self = Self(1 << 10);
    pub const EDITABLE: Self = Self(1 << 11);
    pub const REQUIRED: Self = Self(1 << 12);
    pub const INVALID: Self = Self(1 << 13);

    /// Standard visible + enabled state for static or container widgets.
    pub const fn default_widget() -> Self {
        Self(Self::ENABLED.0 | Self::SENSITIVE.0 | Self::SHOWING.0 | Self::VISIBLE.0)
    }

    /// Standard visible + enabled + focusable state for interactive controls.
    pub const fn interactive() -> Self {
        Self(Self::default_widget().0 | Self::FOCUSABLE.0)
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn bits(self) -> u32 {
        self.0
    }

    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    pub fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }

    pub fn remove(&mut self, other: Self) {
        self.0 &= !other.0;
    }

    pub fn set(&mut self, flag: Self, on: bool) {
        if on {
            self.insert(flag);
        } else {
            self.remove(flag);
        }
    }

    pub const fn with_flag(self, flag: Self, on: bool) -> Self {
        if on {
            Self(self.0 | flag.0)
        } else {
            Self(self.0 & !flag.0)
        }
    }

    /// 64-bit AT-SPI2 state bitmask (`1u64 << AtspiStateType`).
    pub fn atspi_state_bits(self) -> u64 {
        let mut bits = 0u64;
        for flag in A11yStateFlag::ALL {
            if self.contains(flag.mask()) {
                bits |= 1u64 << flag.atspi_state_bit();
            }
        }
        bits
    }

    /// Two 32-bit words `[low, high]` matching AT-SPI2 `Accessible.GetState() -> au`.
    pub fn atspi_state_words(self) -> [u32; 2] {
        let bits = self.atspi_state_bits();
        [(bits & 0xffff_ffff) as u32, (bits >> 32) as u32]
    }

    /// Active flags in canonical enum order.
    pub fn active_flags(self) -> Vec<A11yStateFlag> {
        A11yStateFlag::ALL
            .iter()
            .copied()
            .filter(|f| self.contains(f.mask()))
            .collect()
    }
}

impl BitOr for A11yState {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for A11yState {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl BitAnd for A11yState {
    type Output = Self;
    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

impl BitAndAssign for A11yState {
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

impl Sub for A11yState {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self(self.0 & !rhs.0)
    }
}

impl SubAssign for A11yState {
    fn sub_assign(&mut self, rhs: Self) {
        self.0 &= !rhs.0;
    }
}

impl Not for A11yState {
    type Output = Self;
    fn not(self) -> Self {
        Self(!self.0)
    }
}

impl fmt::Display for A11yState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&str> = self.active_flags().into_iter().map(A11yStateFlag::atspi_name).collect();
        write!(f, "{}", names.join(", "))
    }
}

/// Screen or window rectangle for a semantic accessible node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct A11yBounds {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl A11yBounds {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub const fn contains(self, px: i32, py: i32) -> bool {
        self.w > 0
            && self.h > 0
            && px >= self.x
            && px < self.x.saturating_add(self.w)
            && py >= self.y
            && py < self.y.saturating_add(self.h)
    }
}

/// Live-region politeness for dynamic announcements (`Alert`, status banners).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum A11yLiveRegion {
    #[default]
    Off,
    Polite,
    Assertive,
}

/// One node in an app's semantic accessibility tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A11yNode {
    pub id: String,
    pub parent: Option<String>,
    pub children: Vec<String>,
    pub role: A11yRole,
    pub name: String,
    pub description: Option<String>,
    pub value: Option<String>,
    pub bounds: A11yBounds,
    pub states: A11yState,
    pub shortcut: Option<String>,
    pub live_region: A11yLiveRegion,
}

impl Default for A11yNode {
    fn default() -> Self {
        Self {
            id: String::new(),
            parent: None,
            children: Vec::new(),
            role: A11yRole::Panel,
            name: String::new(),
            description: None,
            value: None,
            bounds: A11yBounds::default(),
            states: A11yState::default_widget(),
            shortcut: None,
            live_region: A11yLiveRegion::Off,
        }
    }
}

impl A11yNode {
    /// Construct a node with sensible defaults for `role`.
    pub fn new(
        id: impl Into<String>,
        role: A11yRole,
        name: impl Into<String>,
        bounds: A11yBounds,
    ) -> Self {
        let mut states = if role.is_interactive() {
            A11yState::interactive()
        } else {
            A11yState::default_widget()
        };
        if matches!(role, A11yRole::TextField | A11yRole::PasswordText) {
            states.insert(A11yState::EDITABLE);
        }
        let live_region = if role == A11yRole::Alert {
            A11yLiveRegion::Assertive
        } else {
            A11yLiveRegion::Off
        };
        Self {
            id: id.into(),
            parent: None,
            children: Vec::new(),
            role,
            name: name.into(),
            description: None,
            value: None,
            bounds,
            states,
            shortcut: None,
            live_region,
        }
    }

    pub fn with_parent(mut self, parent: impl Into<String>) -> Self {
        self.parent = Some(parent.into());
        self
    }

    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        let s = description.into();
        self.description = if s.trim().is_empty() { None } else { Some(s) };
        self
    }

    pub fn with_value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }

    pub fn with_states(mut self, states: A11yState) -> Self {
        self.states = states;
        self
    }

    pub fn with_state(mut self, flag: A11yState, on: bool) -> Self {
        self.states.set(flag, on);
        self
    }

    pub fn with_focused(self, focused: bool) -> Self {
        self.with_state(A11yState::FOCUSED, focused)
    }

    pub fn with_checked(self, checked: bool) -> Self {
        self.with_state(A11yState::CHECKED, checked)
    }

    pub fn with_shortcut(mut self, shortcut: impl Into<String>) -> Self {
        let s = shortcut.into();
        self.shortcut = if s.trim().is_empty() { None } else { Some(s) };
        self
    }

    pub fn with_live_region(mut self, live: A11yLiveRegion) -> Self {
        self.live_region = live;
        self
    }

    /// Extract `(current, min, max)` for AT-SPI2 `org.a11y.atspi.Value` when `value`
    /// holds a numeric or percentage reading (e.g. `"80%"` -> `(80.0, 0.0, 100.0)`).
    pub fn numeric_value(&self) -> Option<(f64, f64, f64)> {
        let raw = self.value.as_deref()?.trim();
        if let Some(pct) = raw.strip_suffix('%') {
            let val = pct.trim().parse::<f64>().ok()?;
            return Some((val, 0.0, 100.0));
        }
        let numeric: String = raw
            .chars()
            .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))
            .collect();
        if numeric.is_empty() {
            return None;
        }
        let val = numeric.parse::<f64>().ok()?;
        let max = if self.role == A11yRole::ProgressBar || self.role == A11yRole::Slider {
            100.0f64.max(val)
        } else {
            val
        };
        Some((val, 0.0f64.min(val), max))
    }
}

/// Semantic change events produced by [`A11yTree::diff_events`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum A11yEvent {
    FocusChanged {
        node_id: String,
        focused: bool,
        speech: String,
    },
    NameChanged {
        node_id: String,
        old_name: String,
        new_name: String,
    },
    StateChanged {
        node_id: String,
        state: A11yStateFlag,
        active: bool,
    },
    ValueChanged {
        node_id: String,
        old_value: Option<String>,
        new_value: Option<String>,
    },
    ChildrenChanged {
        parent_id: String,
        child_id: String,
        added: bool,
        index: usize,
    },
    AlertAnnounced {
        node_id: String,
        message: String,
        assertive: bool,
    },
}

/// Sanitize an arbitrary widget ID into a valid D-Bus object path segment
/// (`[A-Za-z0-9_]+`, hex-escaping any other byte as `_xx`).
pub fn sanitize_dbus_segment(id: &str) -> String {
    if id.is_empty() {
        return "_empty".to_string();
    }
    let mut out = String::with_capacity(id.len());
    for b in id.bytes() {
        if b.is_ascii_alphanumeric() {
            out.push(b as char);
        } else if b == b'_' {
            out.push_str("__");
        } else {
            out.push_str(&format!("_{b:02x}"));
        }
    }
    out
}

/// Full semantic accessibility tree for one window/application frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A11yTree {
    pub app_name: String,
    pub root_id: String,
    nodes: Vec<A11yNode>,
    index_by_id: HashMap<String, usize>,
}

impl A11yTree {
    /// Root node ID used for `/org/a11y/atspi/accessible/root`.
    pub const ROOT_ID: &'static str = "root";

    /// Create an accessibility tree with a root `Application` node (`id = "root"`).
    pub fn new(app_name: impl Into<String>) -> Self {
        let name = app_name.into();
        let root = A11yNode::new(
            Self::ROOT_ID,
            A11yRole::Application,
            name.clone(),
            A11yBounds::default(),
        );
        let mut index_by_id = HashMap::new();
        index_by_id.insert(Self::ROOT_ID.to_string(), 0);
        Self {
            app_name: name,
            root_id: Self::ROOT_ID.to_string(),
            nodes: vec![root],
            index_by_id,
        }
    }

    /// Create a tree with an `Application` root and a top-level `Frame` child (`id = "frame"`).
    pub fn with_frame(
        app_name: impl Into<String>,
        frame_title: impl Into<String>,
        bounds: A11yBounds,
    ) -> Self {
        let mut tree = Self::new(app_name);
        let frame = A11yNode::new("frame", A11yRole::Frame, frame_title, bounds)
            .with_state(A11yState::ACTIVE, true);
        tree.add_child(Self::ROOT_ID, frame);
        tree
    }

    /// Ergonomic helper for adding a widget node right alongside a `HitRect` vector.
    ///
    /// Attaches to `"frame"` if present, otherwise to `"root"`.
    pub fn push_widget(
        &mut self,
        id: impl Into<String>,
        role: A11yRole,
        name: impl Into<String>,
        bounds: A11yBounds,
        states: A11yState,
    ) -> &mut Self {
        let parent_id = if self.index_by_id.contains_key("frame") {
            "frame".to_string()
        } else {
            self.root_id.clone()
        };
        let node = A11yNode::new(id, role, name, bounds).with_states(states);
        self.add_child(&parent_id, node)
    }

    /// Add or update `node` as a child of `parent_id`.
    pub fn add_child(&mut self, parent_id: &str, mut node: A11yNode) -> &mut Self {
        if node.id != self.root_id {
            node.parent = Some(parent_id.to_string());
        }
        self.add_node(node);
        self
    }

    /// Insert or replace `node`, keeping parent/child links consistent.
    pub fn add_node(&mut self, mut node: A11yNode) {
        if node.id == self.root_id {
            node.parent = None;
        }
        let id = node.id.clone();
        let parent_id = node.parent.clone();

        if let Some(&idx) = self.index_by_id.get(&id) {
            let existing_children = self.nodes[idx].children.clone();
            if node.children.is_empty() && !existing_children.is_empty() {
                node.children = existing_children;
            }
            self.nodes[idx] = node;
        } else {
            let idx = self.nodes.len();
            self.nodes.push(node);
            self.index_by_id.insert(id.clone(), idx);
        }

        if let Some(pid) = parent_id {
            if let Some(&pidx) = self.index_by_id.get(&pid) {
                if !self.nodes[pidx].children.iter().any(|c| c == &id) {
                    self.nodes[pidx].children.push(id);
                }
            }
        }
    }

    /// Move `FOCUSED` exclusively to `id`. Returns `false` if `id` is absent.
    pub fn set_focus(&mut self, id: &str) -> bool {
        if !self.index_by_id.contains_key(id) {
            return false;
        }
        for node in &mut self.nodes {
            node.states.set(A11yState::FOCUSED, node.id == id);
        }
        true
    }

    pub fn get(&self, id: &str) -> Option<&A11yNode> {
        self.index_by_id.get(id).and_then(|&i| self.nodes.get(i))
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut A11yNode> {
        self.index_by_id
            .get(id)
            .copied()
            .and_then(|i| self.nodes.get_mut(i))
    }

    pub fn root(&self) -> Option<&A11yNode> {
        self.get(&self.root_id)
    }

    pub fn focused_node(&self) -> Option<&A11yNode> {
        self.nodes
            .iter()
            .find(|n| n.states.contains(A11yState::FOCUSED))
    }

    pub fn nodes(&self) -> &[A11yNode] {
        &self.nodes
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Return the AT-SPI2 D-Bus object path for `id`.
    pub fn object_path(&self, id: &str) -> String {
        object_path_for_id(id, &self.root_id)
    }

    /// Find the deepest visible/sensitive node containing `(px, py)`.
    pub fn hit_test(&self, px: i32, py: i32) -> Option<&A11yNode> {
        self.nodes
            .iter()
            .rev()
            .find(|n| {
                n.id != self.root_id
                    && n.states.contains(A11yState::VISIBLE)
                    && n.bounds.contains(px, py)
            })
    }

    /// Compute ordered semantic change events between `prev` and `next`.
    pub fn diff_events(prev: &Self, next: &Self) -> Vec<A11yEvent> {
        let mut events = Vec::new();

        // 1. Structural child additions / removals.
        for next_node in &next.nodes {
            if let Some(prev_node) = prev.get(&next_node.id) {
                let prev_set: HashSet<&str> =
                    prev_node.children.iter().map(String::as_str).collect();
                let next_set: HashSet<&str> =
                    next_node.children.iter().map(String::as_str).collect();
                for (idx, cid) in prev_node.children.iter().enumerate() {
                    if !next_set.contains(cid.as_str()) {
                        events.push(A11yEvent::ChildrenChanged {
                            parent_id: next_node.id.clone(),
                            child_id: cid.clone(),
                            added: false,
                            index: idx,
                        });
                    }
                }
                for (idx, cid) in next_node.children.iter().enumerate() {
                    if !prev_set.contains(cid.as_str()) {
                        events.push(A11yEvent::ChildrenChanged {
                            parent_id: next_node.id.clone(),
                            child_id: cid.clone(),
                            added: true,
                            index: idx,
                        });
                    }
                }
            } else {
                for (idx, cid) in next_node.children.iter().enumerate() {
                    events.push(A11yEvent::ChildrenChanged {
                        parent_id: next_node.id.clone(),
                        child_id: cid.clone(),
                        added: true,
                        index: idx,
                    });
                }
            }
        }

        // 2. Property, state, and focus transitions.
        let mut newly_focused: Option<&A11yNode> = None;
        let mut focus_cleared: Option<&A11yNode> = None;

        for next_node in &next.nodes {
            if let Some(prev_node) = prev.get(&next_node.id) {
                if prev_node.name != next_node.name {
                    events.push(A11yEvent::NameChanged {
                        node_id: next_node.id.clone(),
                        old_name: prev_node.name.clone(),
                        new_name: next_node.name.clone(),
                    });
                }
                if prev_node.value != next_node.value {
                    events.push(A11yEvent::ValueChanged {
                        node_id: next_node.id.clone(),
                        old_value: prev_node.value.clone(),
                        new_value: next_node.value.clone(),
                    });
                }
                for flag in A11yStateFlag::ALL {
                    let was = prev_node.states.contains(flag.mask());
                    let now = next_node.states.contains(flag.mask());
                    if was != now {
                        events.push(A11yEvent::StateChanged {
                            node_id: next_node.id.clone(),
                            state: flag,
                            active: now,
                        });
                        if flag == A11yStateFlag::Focused {
                            if now {
                                newly_focused = Some(next_node);
                            } else {
                                focus_cleared = Some(next_node);
                            }
                        }
                    }
                }
            } else if next_node.states.contains(A11yState::FOCUSED) {
                events.push(A11yEvent::StateChanged {
                    node_id: next_node.id.clone(),
                    state: A11yStateFlag::Focused,
                    active: true,
                });
                newly_focused = Some(next_node);
            }
        }

        // Check if a previously focused node was removed completely in `next`.
        if newly_focused.is_none() && focus_cleared.is_none() {
            for prev_node in &prev.nodes {
                if prev_node.states.contains(A11yState::FOCUSED) && next.get(&prev_node.id).is_none() {
                    focus_cleared = Some(prev_node);
                    break;
                }
            }
        }

        if let Some(fnode) = newly_focused {
            events.push(A11yEvent::FocusChanged {
                node_id: fnode.id.clone(),
                focused: true,
                speech: describe_for_speech(fnode),
            });
        } else if let Some(lost_node) = focus_cleared {
            events.push(A11yEvent::FocusChanged {
                node_id: lost_node.id.clone(),
                focused: false,
                speech: String::new(),
            });
        }

        // 3. Live-region / Alert announcements.
        for next_node in &next.nodes {
            let is_live = next_node.role == A11yRole::Alert
                || next_node.live_region != A11yLiveRegion::Off;
            if !is_live || !next_node.states.contains(A11yState::SHOWING) {
                continue;
            }
            let should_announce = match prev.get(&next_node.id) {
                None => true,
                Some(prev_node) => {
                    !prev_node.states.contains(A11yState::SHOWING)
                        || prev_node.name != next_node.name
                        || prev_node.value != next_node.value
                        || prev_node.description != next_node.description
                }
            };
            if should_announce {
                let message = describe_for_speech(next_node);
                if !message.is_empty() {
                    events.push(A11yEvent::AlertAnnounced {
                        node_id: next_node.id.clone(),
                        message,
                        assertive: next_node.live_region == A11yLiveRegion::Assertive
                            || next_node.role == A11yRole::Alert,
                    });
                }
            }
        }

        events
    }
}

/// Compute the AT-SPI2 D-Bus object path for `id` (with `"root"` mapped to
/// `/org/a11y/atspi/accessible/root`).
pub fn object_path_for_id(id: &str, root_id: &str) -> String {
    if id == root_id || id == A11yTree::ROOT_ID {
        "/org/a11y/atspi/accessible/root".to_string()
    } else {
        format!("/org/a11y/atspi/accessible/{}", sanitize_dbus_segment(id))
    }
}

/// Format an [`A11yNode`] into natural speech text for screen readers:
/// - `"Dark, radio button, checked"`
/// - `"Accent colour, button"`
/// - `"Volume, slider, 80%"`
///
/// Never exposes literal contents of [`A11yRole::PasswordText`] fields.
pub fn describe_for_speech(node: &A11yNode) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(6);

    let name = node.name.trim();
    if !name.is_empty() {
        parts.push(name.to_string());
    }

    parts.push(node.role.speech_name().to_string());

    if node.role != A11yRole::PasswordText {
        if let Some(val) = node.value.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            parts.push(val.to_string());
        }
    }

    if node.states.contains(A11yState::CHECKED) {
        parts.push("checked".to_string());
    } else if node.role.is_checkable() {
        parts.push("not checked".to_string());
    }

    if node.states.contains(A11yState::SELECTED) {
        parts.push("selected".to_string());
    }
    if node.states.contains(A11yState::EXPANDED) {
        parts.push("expanded".to_string());
    }
    if !node.states.is_empty() && !node.states.contains(A11yState::ENABLED) {
        parts.push("disabled".to_string());
    }
    if node.states.contains(A11yState::REQUIRED) {
        parts.push("required".to_string());
    }
    if node.states.contains(A11yState::INVALID) {
        parts.push("invalid entry".to_string());
    }

    if let Some(desc) = node
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        parts.push(desc.to_string());
    }
    if let Some(sc) = node
        .shortcut
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        parts.push(sc.to_string());
    }

    parts.join(", ")
}

#[cfg(test)]
#[path = "../../tests/unit/src/a11y/tree__tests.rs"]
mod tests;
