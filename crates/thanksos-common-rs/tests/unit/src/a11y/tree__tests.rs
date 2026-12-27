// Tests moved from src/a11y/tree.rs (module `tests`). Compiled only in test builds.
use super::*;
use std::collections::HashSet;

#[test]
fn test_atspi_role_ids_match_specification() {
    let mut seen = HashSet::new();
    for role in A11yRole::ALL {
        assert!(
            seen.insert(role.atspi_role_id()),
            "duplicate role ID for {role:?}"
        );
        assert!(!role.atspi_role_name().is_empty());
        assert!(!role.speech_name().is_empty());
    }
    assert_eq!(A11yRole::Alert.atspi_role_id(), 2);
    assert_eq!(A11yRole::CheckBox.atspi_role_id(), 7);
    assert_eq!(A11yRole::ComboBox.atspi_role_id(), 11);
    assert_eq!(A11yRole::Dialog.atspi_role_id(), 16);
    assert_eq!(A11yRole::Frame.atspi_role_id(), 23);
    assert_eq!(A11yRole::Label.atspi_role_id(), 29);
    assert_eq!(A11yRole::List.atspi_role_id(), 31);
    assert_eq!(A11yRole::ListItem.atspi_role_id(), 32);
    assert_eq!(A11yRole::Menu.atspi_role_id(), 33);
    assert_eq!(A11yRole::MenuItem.atspi_role_id(), 35);
    assert_eq!(A11yRole::PageTab.atspi_role_id(), 37);
    assert_eq!(A11yRole::PageTabList.atspi_role_id(), 38);
    assert_eq!(A11yRole::Panel.atspi_role_id(), 39);
    assert_eq!(A11yRole::PasswordText.atspi_role_id(), 40);
    assert_eq!(A11yRole::ProgressBar.atspi_role_id(), 42);
    assert_eq!(A11yRole::Button.atspi_role_id(), 43);
    assert_eq!(A11yRole::RadioButton.atspi_role_id(), 44);
    assert_eq!(A11yRole::Separator.atspi_role_id(), 50);
    assert_eq!(A11yRole::Slider.atspi_role_id(), 51);
    assert_eq!(A11yRole::StatusBar.atspi_role_id(), 54);
    assert_eq!(A11yRole::ToggleButton.atspi_role_id(), 62);
    assert_eq!(A11yRole::ToolBar.atspi_role_id(), 63);
    assert_eq!(A11yRole::Application.atspi_role_id(), 75);
    assert_eq!(A11yRole::TextField.atspi_role_id(), 79);
    assert_eq!(A11yRole::Heading.atspi_role_id(), 83);
}

#[test]
fn test_state_bitflags_and_atspi_words() {
    let mut s = A11yState::interactive() | A11yState::FOCUSED | A11yState::REQUIRED;
    assert!(s.contains(A11yState::ENABLED));
    assert!(s.contains(A11yState::FOCUSABLE));
    assert!(s.contains(A11yState::FOCUSED));
    assert!(s.contains(A11yState::REQUIRED));
    assert!(!s.contains(A11yState::INVALID));

    let words = s.atspi_state_words();
    // Enabled(8), Focusable(11), Focused(12), Sensitive(24), Showing(25), Visible(30)
    let expected_lo = (1u32 << 8) | (1u32 << 11) | (1u32 << 12) | (1u32 << 24) | (1u32 << 25) | (1u32 << 30);
    // Required(33) -> bit 1 in high 32-bit word
    let expected_hi = 1u32 << (33 - 32);
    assert_eq!(words, [expected_lo, expected_hi]);

    s.set(A11yState::INVALID, true);
    s.remove(A11yState::FOCUSED);
    assert_eq!(s.atspi_state_words()[1], (1u32 << 1) | (1u32 << (36 - 32)));
}

#[test]
fn test_describe_for_speech_examples_and_password_privacy() {
    let dark_radio = A11yNode::new(
        "mode:dark",
        A11yRole::RadioButton,
        "Dark",
        A11yBounds::new(10, 10, 90, 32),
    )
    .with_checked(true);
    assert_eq!(describe_for_speech(&dark_radio), "Dark, radio button, checked");

    let accent_btn = A11yNode::new(
        "accent:pick",
        A11yRole::Button,
        "Accent colour",
        A11yBounds::new(10, 50, 140, 36),
    );
    assert_eq!(describe_for_speech(&accent_btn), "Accent colour, button");

    let vol_slider = A11yNode::new(
        "slider:vol",
        A11yRole::Slider,
        "Volume",
        A11yBounds::new(10, 100, 200, 28),
    )
    .with_value("80%");
    assert_eq!(describe_for_speech(&vol_slider), "Volume, slider, 80%");
    assert_eq!(vol_slider.numeric_value(), Some((80.0, 0.0, 100.0)));

    // Password fields must never speak secret values.
    let pw = A11yNode::new(
        "auth:pw",
        A11yRole::PasswordText,
        "Passphrase",
        A11yBounds::new(10, 140, 220, 32),
    )
    .with_value("super-secret-value");
    let spoken = describe_for_speech(&pw);
    assert_eq!(spoken, "Passphrase, password text");
    assert!(!spoken.contains("super-secret"));

    // Unchecked, disabled, required, and invalid states format cleanly.
    let cb = A11yNode::new(
        "opt:terms",
        A11yRole::CheckBox,
        "Accept terms",
        A11yBounds::new(10, 180, 180, 24),
    )
    .with_states(
        A11yState::VISIBLE | A11yState::SHOWING | A11yState::REQUIRED | A11yState::INVALID,
    );
    assert_eq!(
        describe_for_speech(&cb),
        "Accept terms, check box, not checked, disabled, required, invalid entry"
    );
}

#[test]
fn test_tree_build_diff_focus_state_value_children_and_alert_events() {
    let mut prev = A11yTree::with_frame(
        "thanksos-settings",
        "Settings",
        A11yBounds::new(0, 0, 900, 640),
    );
    prev.push_widget(
        "mode:dark",
        A11yRole::RadioButton,
        "Dark",
        A11yBounds::new(20, 40, 100, 32),
        A11yState::interactive() | A11yState::FOCUSED,
    )
    .push_widget(
        "slider:vol",
        A11yRole::Slider,
        "Volume",
        A11yBounds::new(20, 90, 200, 28),
        A11yState::interactive(),
    );
    prev.get_mut("slider:vol").unwrap().value = Some("50%".into());

    let mut next = prev.clone();
    next.set_focus("slider:vol");
    next.get_mut("mode:dark")
        .unwrap()
        .states
        .insert(A11yState::CHECKED);
    next.get_mut("slider:vol").unwrap().name = "Master Volume".into();
    next.get_mut("slider:vol").unwrap().value = Some("80%".into());
    next.push_widget(
        "alert:saved",
        A11yRole::Alert,
        "Settings saved",
        A11yBounds::new(20, 560, 300, 40),
        A11yState::default_widget(),
    );

    let events = A11yTree::diff_events(&prev, &next);

    assert!(events.contains(&A11yEvent::ChildrenChanged {
        parent_id: "frame".into(),
        child_id: "alert:saved".into(),
        added: true,
        index: 2,
    }));
    assert!(events.contains(&A11yEvent::NameChanged {
        node_id: "slider:vol".into(),
        old_name: "Volume".into(),
        new_name: "Master Volume".into(),
    }));
    assert!(events.contains(&A11yEvent::ValueChanged {
        node_id: "slider:vol".into(),
        old_value: Some("50%".into()),
        new_value: Some("80%".into()),
    }));
    assert!(events.contains(&A11yEvent::StateChanged {
        node_id: "mode:dark".into(),
        state: A11yStateFlag::Checked,
        active: true,
    }));
    assert!(events.contains(&A11yEvent::StateChanged {
        node_id: "mode:dark".into(),
        state: A11yStateFlag::Focused,
        active: false,
    }));
    assert!(events.contains(&A11yEvent::StateChanged {
        node_id: "slider:vol".into(),
        state: A11yStateFlag::Focused,
        active: true,
    }));
    assert!(events.contains(&A11yEvent::FocusChanged {
        node_id: "slider:vol".into(),
        focused: true,
        speech: "Master Volume, slider, 80%".into(),
    }));
    assert!(events.contains(&A11yEvent::AlertAnnounced {
        node_id: "alert:saved".into(),
        message: "Settings saved, alert".into(),
        assertive: true,
    }));

    assert_eq!(prev.object_path("root"), "/org/a11y/atspi/accessible/root");
    let mode_path = prev.object_path("mode:dark");
    assert!(mode_path.starts_with("/org/a11y/atspi/accessible/mode_3adark"));
}
