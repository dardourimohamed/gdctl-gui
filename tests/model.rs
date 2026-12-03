//! Rules-engine tests: the fixture is a four-monitor session with one shared
//! logical monitor (eDP-1 + HDMI-1 at 1920x1080), one standalone monitor (DP-1)
//! and one that is off (DP-2, which only offers 1920x1080 at scale 1).

use gdctl_gui::model::draft::{Draft, Method};
use gdctl_gui::model::geometry::{self, Rect};
use gdctl_gui::model::state::{Assignment, DisplayState, LayoutMode};
use gdctl_gui::model::validate::{self, Code};

fn state() -> DisplayState {
    serde_json::from_str::<DisplayState>(include_str!("state_fixture.json"))
        .expect("fixture parses")
}

fn codes(draft: &Draft, state: &DisplayState) -> Vec<Code> {
    validate::validate(draft, state)
        .iter()
        .map(|i| i.code)
        .collect()
}

#[test]
fn current_configuration_validates_and_reports_no_change() {
    let state = state();
    let draft = Draft::from_state(&state);
    assert_eq!(state.monitors.len(), 4);
    assert_eq!(draft.groups.len(), 2);
    assert!(draft.groups[0].is_shared());
    assert!(!draft.groups[1].is_shared());
    assert_eq!(validate::validate(&draft, &state), vec![]);
    assert!(!draft.changed(&state));
    assert_eq!(draft.assignment("DP-2"), Assignment::Off);
    assert_eq!(draft.assignment("HDMI-1"), Assignment::Group(0));
    assert_eq!(
        draft.rect(&state, 1).unwrap(),
        Rect::new(1920, 0, 2560, 1440)
    );
    let backlight = state.monitor("eDP-1").unwrap().backlight.clone().unwrap();
    assert_eq!((backlight.value, backlight.max), (55, 100));
}

#[test]
fn merging_adopts_the_shared_resolution() {
    let state = state();
    let mut draft = Draft::from_state(&state);
    draft.merge_into(&state, "DP-2", 0).unwrap();

    assert_eq!(draft.groups.len(), 2, "the tray entry is gone");
    assert_eq!(draft.groups[0].connectors(), ["DP-2", "eDP-1", "HDMI-1"]);
    for monitor in &draft.groups[0].monitors {
        assert_eq!(
            monitor.mode,
            "1920x1080@60.000",
            "{connector} follows the group",
            connector = monitor.connector
        );
    }
    assert_eq!(codes(&draft, &state), vec![]);
    assert!(draft.changed(&state));
}

#[test]
fn a_scale_has_to_be_offered_by_every_member() {
    let state = state();
    let mut draft = Draft::from_state(&state);
    draft.merge_into(&state, "DP-2", 0).unwrap();
    assert_eq!(draft.allowed_scales(&state, 0), vec![1.0]);

    draft.set_scale(0, 1.25);
    assert!(codes(&draft, &state).contains(&Code::ScaleUnsupported));

    draft.repair_scale(&state, 0);
    assert_eq!(draft.groups[0].scale, 1.0);
    assert_eq!(codes(&draft, &state), vec![]);
}

#[test]
fn superimposed_monitors_need_one_resolution() {
    let state = state();
    let mut draft = Draft::from_state(&state);
    // Reached past set_mode() on purpose: set_mode() keeps a group consistent,
    // this checks what the rules engine says when it is not.
    draft.groups[0]
        .monitors
        .iter_mut()
        .find(|m| m.connector == "eDP-1")
        .unwrap()
        .mode = "2880x1800@120.000".into();
    assert!(codes(&draft, &state).contains(&Code::MixedResolutions));
}

#[test]
fn screens_may_not_overlap_and_may_not_float() {
    let state = state();
    let mut draft = Draft::from_state(&state);

    draft.set_rect(1, 900, 0);
    let found = codes(&draft, &state);
    assert!(found.contains(&Code::Overlap), "{found:?}");

    draft.set_rect(1, 2560, 0);
    let found = codes(&draft, &state);
    assert!(!found.contains(&Code::Overlap));
    assert!(found.contains(&Code::NotAdjacent), "{found:?}");

    draft.set_rect(1, 1920, 0);
    assert_eq!(codes(&draft, &state), vec![]);
}

#[test]
fn the_layout_has_to_start_at_the_origin() {
    let state = state();
    let mut draft = Draft::from_state(&state);
    draft.groups[0].x = 100;
    draft.groups[1].x = 2020;
    assert_eq!(codes(&draft, &state), vec![Code::Offset]);

    draft.normalize(&state);
    assert_eq!(codes(&draft, &state), vec![]);
    assert_eq!(draft.groups[0].x, 0);
    assert_eq!(draft.groups[1].x, 1920);
}

#[test]
fn exactly_one_logical_monitor_is_primary() {
    let state = state();
    let mut draft = Draft::from_state(&state);

    draft.set_primary(1);
    assert_eq!(codes(&draft, &state), vec![]);
    assert!(draft.groups[1].primary && !draft.groups[0].primary);

    draft.groups[0].primary = true;
    assert_eq!(codes(&draft, &state), vec![Code::MultiplePrimary]);

    draft.groups[0].primary = false;
    draft.groups[1].primary = false;
    assert_eq!(codes(&draft, &state), vec![Code::MissingPrimary]);
}

#[test]
fn physical_layout_mode_rejects_fractions_and_asks_for_a_new_mode() {
    let state = state();
    let mut draft = Draft::from_state(&state);
    draft.layout_mode = LayoutMode::Physical;
    draft.groups[0].scale = 1.5;
    assert!(codes(&draft, &state).contains(&Code::PhysicalScaleFractional));

    let argv = draft.gdctl_argv(&state, Method::Persistent);
    let position = argv
        .iter()
        .position(|a| a == "-l")
        .expect("layout mode flag");
    assert_eq!(argv[position + 1], "physical");
}

#[test]
fn leasing_takes_a_monitor_out_of_the_layout() {
    let state = state();
    let mut draft = Draft::from_state(&state);
    draft.lease(&state, "DP-2").unwrap();
    assert_eq!(draft.assignment("DP-2"), Assignment::Lease);
    let argv = draft.gdctl_argv(&state, Method::Persistent);
    assert!(argv.windows(2).any(|w| w == ["-e", "DP-2"]));

    draft.leased.push("eDP-1".into());
    assert!(codes(&draft, &state).contains(&Code::LeaseConflict));
}

#[test]
fn turning_a_screen_off_and_back_on() {
    let state = state();
    let mut draft = Draft::from_state(&state);
    draft.disable(&state, "DP-1").unwrap();
    assert_eq!(
        draft.groups.len(),
        1,
        "the standalone logical monitor went away"
    );
    assert_eq!(draft.assignment("DP-1"), Assignment::Off);

    let index = draft.enable(&state, "DP-1", (1920, 0)).unwrap();
    assert_eq!(draft.groups[index].connectors(), ["DP-1"]);
    assert_eq!(codes(&draft, &state), vec![]);
}

#[test]
fn detaching_the_last_member_of_a_group_does_not_lose_it() {
    let state = state();
    let mut draft = Draft::from_state(&state);
    let index = draft.detach(&state, "HDMI-1", (0, 1080)).unwrap();
    assert_eq!(draft.groups[index].connectors(), ["HDMI-1"]);
    assert_eq!(draft.groups[0].connectors(), ["eDP-1"]);
    assert!(
        draft.groups[0].primary,
        "the primary flag stays with the group it was on"
    );
    assert_eq!(codes(&draft, &state), vec![]);
}

#[test]
fn x11_sessions_reject_mixed_scales() {
    let mut state = state();
    state.session_is_x11 = true;
    let mut draft = Draft::from_state(&state);
    assert_eq!(codes(&draft, &state), vec![]);

    draft.set_scale(1, 1.25);
    assert!(codes(&draft, &state).contains(&Code::GlobalScaleUniform));
}

#[test]
fn command_line_is_what_gdctl_expects() {
    let state = state();
    let draft = Draft::from_state(&state);
    let expected = [
        "gdctl",
        "set",
        "-P",
        "-L",
        "-M",
        "eDP-1",
        "-m",
        "1920x1080@60.000",
        "-c",
        "default",
        "-r",
        "auto",
        "-M",
        "HDMI-1",
        "-m",
        "1920x1080@60.000",
        "-c",
        "default",
        "-r",
        "limited",
        "-s",
        "1",
        "-t",
        "normal",
        "-p",
        "-x",
        "0",
        "-y",
        "0",
        "-L",
        "-M",
        "DP-1",
        "-m",
        "2560x1440@59.951",
        "-c",
        "default",
        "-r",
        "auto",
        "-s",
        "1",
        "-t",
        "normal",
        "-x",
        "1920",
        "-y",
        "0",
    ];
    assert_eq!(draft.gdctl_argv(&state, Method::Persistent), expected);
    assert!(draft
        .command_line(&state, Method::Persistent)
        .starts_with("gdctl set -P -L -M eDP-1 -m 1920x1080@60.000"));

    let verify = draft.gdctl_argv(&state, Method::Verify);
    assert_eq!(verify[2], "-V");
    assert!(!verify.iter().any(|a| a == "-P"));

    // A temporary config carries neither -P nor -V.
    let temporary = draft.gdctl_argv(&state, Method::Temporary);
    assert_eq!(&temporary[2..4], ["-L", "-M"]);
}

#[test]
fn dragging_snaps_to_the_neighbour_edge() {
    let others = vec![("DP-1", Rect::new(0, 0, 1920, 1080))];
    let snap =
        geometry::pick_snap((1280, 720), &others, (1908, 100), geometry::Axis::Vertical).unwrap();
    assert_eq!(snap.anchor, "DP-1");
    assert_eq!(
        snap.rect.x, 1920,
        "the gap closes instead of the drop position holding"
    );
    assert_eq!(
        snap.rect.y, 100,
        "it stays where the user put it along the edge"
    );
    assert_eq!(snap.axis, geometry::Axis::Vertical);
    assert_eq!(snap.distance, 12);

    // Further than the snap distance the drop position wins.
    assert!(
        geometry::pick_snap((1280, 720), &others, (1960, 100), geometry::Axis::Vertical).is_none()
    );
    // A drop that would sit inside the neighbour is not offered.
    assert!(
        geometry::pick_snap((1280, 720), &others, (900, 100), geometry::Axis::Vertical).is_none()
    );
}

#[test]
fn arranged_layouts_are_valid() {
    let sizes = [(1920, 1080), (2560, 1440), (1280, 1024), (3840, 2160)];
    let rects = geometry::auto_arrange(&sizes);
    assert_eq!(rects.len(), sizes.len());
    let (min_x, min_y, _, _) = geometry::bounding_box(&rects);
    assert_eq!((min_x, min_y), (0, 0));
    assert!(geometry::connected(&rects));
    for (a, first) in rects.iter().enumerate() {
        for second in rects.iter().skip(a + 1) {
            assert!(!first.overlaps_with(second), "{first:?} {second:?}");
        }
    }
}

#[test]
fn undo_drops_the_redo_branch_on_a_new_edit() {
    let mut session = gdctl_gui::ui::Session::new(state());
    assert!(!session.can_undo() && !session.can_redo());

    session.draft.set_scale(0, 2.0);
    session.commit();
    session.draft.set_scale(0, 1.0);
    session.commit();
    assert!(session.can_undo());

    session.undo();
    assert!(session.can_redo());
    session.draft.set_scale(1, 1.25);
    session.commit();
    assert!(!session.can_redo(), "a new edit replaces the undone branch");

    while session.can_undo() {
        session.undo();
    }
    assert!(!session.draft.changed(&session.state));
}
