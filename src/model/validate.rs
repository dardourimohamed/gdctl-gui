//! Pre-flight checks that mirror the compositor's own rejections, so a layout
//! the canvas shows is a layout `ApplyMonitorsConfig` accepts. Messages use the
//! compositor's wording wherever it has one.

use crate::model::draft::Draft;
use crate::model::geometry::{self, Rect};
use crate::model::state::{DisplayState, LayoutMode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    /// Nothing left to drive.
    Empty,
    /// A logical monitor with no monitor in it.
    GroupEmpty,
    /// Superimposed monitors disagree on resolution.
    MixedResolutions,
    /// Scale not offered by every monitor of a group.
    ScaleUnsupported,
    /// Physical layout mode rejects fractional scales.
    PhysicalScaleFractional,
    Overlap,
    NotAdjacent,
    Offset,
    MissingPrimary,
    MultiplePrimary,
    LeaseConflict,
    UnknownMode,
    ColorModeUnsupported,
    LayoutModeUnsupported,
    /// X11 sessions cannot mix scale factors.
    GlobalScaleUniform,
    MonitorUnknown,
}

/// One problem with the draft, naming the monitors it concerns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub code: Code,
    pub connectors: Vec<String>,
    pub group: Option<usize>,
    pub message: String,
}

fn issue(code: Code, connectors: Vec<String>, group: Option<usize>, message: String) -> Issue {
    Issue {
        code,
        connectors,
        group,
        message,
    }
}

/// Everything wrong with `draft`, in the order the compositor would notice it.
pub fn validate(draft: &Draft, state: &DisplayState) -> Vec<Issue> {
    let mut issues = Vec::new();

    if draft.groups.is_empty() {
        issues.push(issue(
            Code::Empty,
            Vec::new(),
            None,
            "Monitors config incomplete".into(),
        ));
        return issues;
    }

    for (index, group) in draft.groups.iter().enumerate() {
        let connectors: Vec<String> = group.connectors();

        if group.monitors.is_empty() {
            issues.push(issue(
                Code::GroupEmpty,
                connectors,
                Some(index),
                "Logical monitor empty".into(),
            ));
            continue;
        }

        let mut resolvable = true;
        for monitor in &group.monitors {
            let Some(info) = state.monitor(&monitor.connector) else {
                issues.push(issue(
                    Code::MonitorUnknown,
                    vec![monitor.connector.clone()],
                    Some(index),
                    format!("Monitor {} not found", monitor.connector),
                ));
                resolvable = false;
                continue;
            };
            if info.mode(&monitor.mode).is_none() {
                issues.push(issue(
                    Code::UnknownMode,
                    vec![monitor.connector.clone()],
                    Some(index),
                    format!(
                        "No mode {} available for {}",
                        monitor.mode, monitor.connector
                    ),
                ));
                resolvable = false;
            }
            if !info.supported_color_modes().contains(&monitor.color_mode) {
                issues.push(issue(
                    Code::ColorModeUnsupported,
                    vec![monitor.connector.clone()],
                    Some(index),
                    format!(
                        "Color mode {} is not supported by {}",
                        monitor.color_mode, monitor.connector
                    ),
                ));
            }
        }
        if !resolvable {
            continue;
        }

        if group.is_shared() && draft.common_resolution(state, index).is_none() {
            issues.push(issue(
                Code::MixedResolutions,
                connectors.clone(),
                Some(index),
                "Different monitor resolutions within the same logical monitor".into(),
            ));
            continue;
        }

        let allowed = draft.allowed_scales(state, index);
        let scale = group.scale;
        if draft.layout_mode == LayoutMode::Physical && (scale - scale.round()).abs() > 1e-9 {
            issues.push(issue(
                Code::PhysicalScaleFractional,
                connectors.clone(),
                Some(index),
                format!(
                    "Scale {} is not valid in physical layout mode, which needs a whole number",
                    scale
                ),
            ));
        } else if !allowed.contains(&scale) {
            issues.push(issue(
                Code::ScaleUnsupported,
                connectors.clone(),
                Some(index),
                format!(
                    "Scale {} is not supported by every monitor in this group",
                    scale
                ),
            ));
        }
    }

    for connector in &draft.leased {
        if draft.group_of(connector).is_some() {
            issues.push(issue(
                Code::LeaseConflict,
                vec![connector.clone()],
                None,
                format!("{connector} is in a logical monitor and cannot be leased"),
            ));
        }
    }

    let entries = draft.rects(state);
    let rects: Vec<Rect> = entries.iter().map(|(_, rect)| *rect).collect();

    let (min_x, min_y, _, _) = geometry::bounding_box(&rects);
    if min_x != 0 || min_y != 0 {
        issues.push(issue(
            Code::Offset,
            Vec::new(),
            None,
            "Logical monitors positions are offset".into(),
        ));
    }

    for (a, rect_a) in rects.iter().enumerate() {
        for (b, rect_b) in rects.iter().enumerate().skip(a + 1) {
            if rect_a.overlaps_with(rect_b) {
                issues.push(issue(
                    Code::Overlap,
                    vec![connectors_of(draft, a), connectors_of(draft, b)],
                    Some(a),
                    format!(
                        "{} overlaps {}",
                        draft.label(state, a),
                        draft.label(state, b)
                    ),
                ));
            }
        }
    }

    if entries.len() > 1 {
        let reachable = geometry::connected_from(&rects, 0);
        for (index, _) in &entries {
            if !reachable.contains(index) {
                issues.push(issue(
                    Code::NotAdjacent,
                    draft.groups[*index].connectors(),
                    Some(*index),
                    format!(
                        "{} is not adjacent to the rest of the layout",
                        draft.label(state, *index)
                    ),
                ));
            }
        }
    }

    let primaries: Vec<usize> = draft
        .groups
        .iter()
        .enumerate()
        .filter(|(_, g)| g.primary)
        .map(|(i, _)| i)
        .collect();
    match primaries.len() {
        0 => issues.push(issue(
            Code::MissingPrimary,
            Vec::new(),
            None,
            "Config is missing primary logical".into(),
        )),
        n if n > 1 => issues.push(issue(
            Code::MultiplePrimary,
            primaries
                .iter()
                .flat_map(|i| draft.groups[*i].connectors())
                .collect(),
            None,
            "Config contains multiple primary logical monitors".into(),
        )),
        _ => {}
    }

    if state.session_is_x11 {
        let scales: Vec<f64> = draft.groups.iter().map(|g| g.scale).collect();
        if scales.windows(2).any(|w| w[0] != w[1]) {
            issues.push(issue(
                Code::GlobalScaleUniform,
                Vec::new(),
                None,
                "Logical monitor scales must be identical on an X11 session".into(),
            ));
        }
    }

    if draft.layout_mode != state.layout_mode && !state.supports_layout_mode_change {
        issues.push(issue(
            Code::LayoutModeUnsupported,
            Vec::new(),
            None,
            "Layout mode cannot be changed by this system".into(),
        ));
    }

    issues
}

fn connectors_of(draft: &Draft, index: usize) -> String {
    draft
        .groups
        .get(index)
        .map(|g| g.connectors().join("+"))
        .unwrap_or_default()
}

/// One-line summary for the banner.
pub fn headline(issues: &[Issue]) -> String {
    match issues.len() {
        0 => String::new(),
        1 => issues[0].message.clone(),
        n => format!(
            "{n} problems: {}",
            issues
                .iter()
                .map(|i| i.message.as_str())
                .collect::<Vec<_>>()
                .join(" · ")
        ),
    }
}
