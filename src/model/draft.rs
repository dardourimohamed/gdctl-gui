//! The editable configuration: what the user is building, and how it turns into
//! a `gdctl set` command line.

use crate::model::geometry::{self, Rect};
use crate::model::state::{
    Assignment, ColorMode, DisplayState, LayoutMode, ModeInfo, MonitorInfo, RgbRange, Transform,
};
use serde::{Deserialize, Serialize};

pub type Result<T, E = String> = std::result::Result<T, E>;

/// One monitor inside a draft logical monitor: the `gdctl -M` block.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MonitorDraft {
    pub connector: String,
    /// Mode name as `gdctl --mode` takes it, e.g. `2880x1800@120.000+vrr`.
    pub mode: String,
    pub color_mode: ColorMode,
    pub rgb_range: RgbRange,
}

/// A `gdctl -L` block: monitors sharing one viewport, or a single monitor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GroupDraft {
    pub monitors: Vec<MonitorDraft>,
    pub scale: f64,
    pub transform: Transform,
    pub primary: bool,
    pub x: i32,
    pub y: i32,
}

impl GroupDraft {
    pub fn connectors(&self) -> Vec<String> {
        self.monitors.iter().map(|m| m.connector.clone()).collect()
    }

    /// Monitors superimposed on one viewport.
    pub fn is_shared(&self) -> bool {
        self.monitors.len() > 1
    }
}

/// The whole configuration the user is editing.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Draft {
    pub layout_mode: LayoutMode,
    pub groups: Vec<GroupDraft>,
    /// Connectors handed to a client with `--for-lease-monitor`.
    pub leased: Vec<String>,
    /// Connectors driven by nothing.
    pub off: Vec<String>,
}

/// How to hand a draft to the compositor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Default: reverted when the session ends.
    Temporary,
    /// `--persistent`: written to monitors.xml.
    Persistent,
    /// `--verify`: checked by mutter, not applied.
    Verify,
}

/// Scale formatted the way `gdctl --scale` expects: the shortest form that parses
/// back to the same double.
pub fn format_scale(scale: f64) -> String {
    format!("{scale}")
}

impl Draft {
    /// The configuration as it is right now, ready to be edited.
    pub fn from_state(state: &DisplayState) -> Draft {
        let mut groups = Vec::new();
        for lm in &state.logical_monitors {
            let mut monitors = Vec::new();
            for connector in &lm.connectors {
                let Some(monitor) = state.monitor(connector) else {
                    continue;
                };
                let Some(mode) = monitor.default_mode() else {
                    continue;
                };
                monitors.push(MonitorDraft {
                    connector: connector.clone(),
                    mode: mode.name.clone(),
                    color_mode: monitor.color_mode,
                    rgb_range: monitor.rgb_range,
                });
            }
            if monitors.is_empty() {
                continue;
            }
            monitors.sort_by(|a, b| by_connector(&a.connector, &b.connector));
            groups.push(GroupDraft {
                monitors,
                scale: lm.scale,
                transform: lm.transform,
                primary: lm.is_primary,
                x: lm.x,
                y: lm.y,
            });
        }

        let mut leased = Vec::new();
        let mut off = Vec::new();
        for monitor in &state.monitors {
            if state.group_of(&monitor.connector).is_some() {
                continue;
            }
            if monitor.is_for_lease {
                leased.push(monitor.connector.clone());
            } else {
                off.push(monitor.connector.clone());
            }
        }

        Draft {
            layout_mode: state.layout_mode,
            groups,
            leased,
            off,
        }
    }

    pub fn group_of(&self, connector: &str) -> Option<usize> {
        self.groups
            .iter()
            .position(|g| g.monitors.iter().any(|m| m.connector == connector))
    }

    pub fn assignment(&self, connector: &str) -> Assignment {
        if let Some(index) = self.group_of(connector) {
            return Assignment::Group(index);
        }
        if self.leased.iter().any(|c| c == connector) {
            Assignment::Lease
        } else {
            Assignment::Off
        }
    }

    pub fn group(&self, index: usize) -> Option<&GroupDraft> {
        self.groups.get(index)
    }

    pub fn monitors(&self) -> Vec<&MonitorDraft> {
        self.groups.iter().flat_map(|g| g.monitors.iter()).collect()
    }

    pub fn monitor_mut(&mut self, connector: &str) -> Option<&mut MonitorDraft> {
        self.groups
            .iter_mut()
            .flat_map(|g| g.monitors.iter_mut())
            .find(|m| m.connector == connector)
    }

    /// Human name of a draft logical monitor, e.g. `Built-in display + HDMI-1`.
    pub fn label(&self, state: &DisplayState, index: usize) -> String {
        let Some(group) = self.groups.get(index) else {
            return format!("logical monitor #{}", index + 1);
        };
        let names: Vec<String> = group
            .monitors
            .iter()
            .map(|m| match state.monitor(&m.connector) {
                Some(monitor) => monitor.title(),
                None => m.connector.clone(),
            })
            .collect();
        names.join(" + ")
    }

    /// Layout rect of one draft logical monitor; `None` when its mode is gone.
    pub fn rect(&self, state: &DisplayState, index: usize) -> Option<Rect> {
        let group = self.groups.get(index)?;
        let mode = self.mode_of(state, group.monitors.first()?)?;
        Some(geometry::group_rect(
            group.x,
            group.y,
            mode,
            group.transform,
            group.scale,
            self.layout_mode,
        ))
    }

    /// Rects of every logical monitor whose modes resolve, with their index.
    pub fn rects(&self, state: &DisplayState) -> Vec<(usize, Rect)> {
        (0..self.groups.len())
            .filter_map(|i| self.rect(state, i).map(|r| (i, r)))
            .collect()
    }

    pub fn size_of(&self, state: &DisplayState, index: usize) -> Option<(i32, i32)> {
        self.rect(state, index).map(|r| (r.w, r.h))
    }

    fn mode_of<'a>(&self, state: &'a DisplayState, monitor: &MonitorDraft) -> Option<&'a ModeInfo> {
        state.monitor(&monitor.connector)?.mode(&monitor.mode)
    }

    /// Move one logical monitor, then shift the layout back to the origin, which
    /// the compositor requires.
    pub fn move_group(&mut self, state: &DisplayState, index: usize, x: i32, y: i32) {
        self.set_rect(index, x, y);
        self.normalize(state);
    }

    pub fn set_rect(&mut self, index: usize, x: i32, y: i32) {
        if let Some(group) = self.groups.get_mut(index) {
            group.x = x;
            group.y = y;
        }
    }

    /// Shift every logical monitor so the layout starts at `(0, 0)`.
    pub fn normalize(&mut self, state: &DisplayState) {
        let entries = self.rects(state);
        if entries.is_empty() {
            return;
        }
        let mut rects: Vec<Rect> = entries.iter().map(|(_, rect)| *rect).collect();
        geometry::normalize(&mut rects);
        for ((index, _), rect) in entries.iter().zip(&rects) {
            if let Some(group) = self.groups.get_mut(*index) {
                group.x = rect.x;
                group.y = rect.y;
            }
        }
    }

    /// Resolution every member of a group agrees on, when they agree.
    pub fn common_resolution(&self, state: &DisplayState, index: usize) -> Option<(i32, i32)> {
        let group = self.groups.get(index)?;
        let mut common: Option<(i32, i32)> = None;
        for monitor in &group.monitors {
            let mode = self.mode_of(state, monitor)?;
            match common {
                None => common = Some(mode.resolution()),
                Some(res) if res != mode.resolution() => return None,
                Some(_) => {}
            }
        }
        common
    }

    /// Scales accepted by every member's selected mode; whole numbers only in
    /// physical layout mode, where mutter rejects fractional scales.
    pub fn allowed_scales(&self, state: &DisplayState, index: usize) -> Vec<f64> {
        let Some(group) = self.groups.get(index) else {
            return vec![1.0];
        };
        let mut scales: Option<Vec<f64>> = None;
        for monitor in &group.monitors {
            let Some(mode) = self.mode_of(state, monitor) else {
                continue;
            };
            let supported = sorted_scales(&mode.supported_scales);
            scales = Some(match scales {
                None => supported,
                Some(current) => current
                    .into_iter()
                    .filter(|s| supported.iter().any(|o| o == s))
                    .collect(),
            });
        }
        let mut scales = scales.unwrap_or_else(|| vec![1.0]);
        if self.layout_mode == LayoutMode::Physical {
            scales.retain(|s| (s - s.round()).abs() < 1e-9);
        }
        if scales.is_empty() {
            scales.push(1.0);
        }
        scales
    }

    /// Snap a group's scale to the nearest accepted one, so a mode change or a
    /// merge leaves the draft applicable rather than red.
    pub fn repair_scale(&mut self, state: &DisplayState, index: usize) {
        let allowed = self.allowed_scales(state, index);
        let Some(group) = self.groups.get_mut(index) else {
            return;
        };
        if allowed.contains(&group.scale) {
            return;
        }
        let wanted = group.scale;
        if let Some(best) = allowed.iter().min_by(|a, b| {
            distance(**a, wanted)
                .partial_cmp(&distance(**b, wanted))
                .unwrap_or(std::cmp::Ordering::Equal)
        }) {
            group.scale = *best;
        }
    }

    /// Superimpose a monitor onto another logical monitor.
    ///
    /// The incoming monitor is retuned to the group's resolution when it does not
    /// offer it, which is what mutter requires of monitors sharing a viewport.
    pub fn merge_into(
        &mut self,
        state: &DisplayState,
        connector: &str,
        target: usize,
    ) -> Result<()> {
        let source = self.group_of(connector);
        if source == Some(target) {
            return Ok(());
        }
        let target_res = self
            .common_resolution(state, target)
            .ok_or_else(|| "The target logical monitor has no usable mode".to_string())?;
        let monitor = state
            .monitor(connector)
            .ok_or_else(|| format!("Monitor {connector} not found"))?;
        let keep = self
            .monitor_mut(connector)
            .map(|m| m.mode.clone())
            .unwrap_or_default();
        let mode = pick_mirror_mode(monitor, target_res, &keep)
            .ok_or_else(|| {
                format!(
                    "{} offers no mode at {}x{}",
                    monitor.title(),
                    target_res.0,
                    target_res.1
                )
            })?
            .clone();
        let label = self.label(state, target);
        let was_primary = source.map(|s| self.groups[s].primary).unwrap_or(false);

        if let Some(source) = source {
            self.remove_monitor_from(source, connector);
        }
        self.remove_tray(connector);
        let Some(group) = self.groups.get_mut(target) else {
            return Err(format!("{label} vanished"));
        };
        group.monitors.push(MonitorDraft {
            connector: connector.to_string(),
            mode: mode.name,
            color_mode: monitor.color_mode,
            rgb_range: monitor.rgb_range,
        });
        group
            .monitors
            .sort_by(|a, b| by_connector(&a.connector, &b.connector));
        if was_primary {
            group.primary = true;
        }
        let member = group.monitors[0].connector.clone();
        self.drop_empty_groups();
        let target = self.group_of(&member).unwrap_or(target);
        self.dedupe_primary();
        self.repair_scale(state, target);
        Ok(())
    }

    /// Split one monitor out of its logical monitor into a new standalone one.
    /// Returns the new group index.
    pub fn detach(
        &mut self,
        state: &DisplayState,
        connector: &str,
        at: (i32, i32),
    ) -> Result<usize> {
        let index = self
            .group_of(connector)
            .ok_or_else(|| format!("{connector} is not part of a logical monitor"))?;
        if self.groups[index].monitors.len() < 2 {
            return Err(format!(
                "{connector} is already a standalone logical monitor"
            ));
        }
        let member = self.groups[index]
            .monitors
            .iter()
            .find(|m| m.connector == connector)
            .cloned()
            .ok_or_else(|| format!("{connector} vanished"))?;
        let transform = self.groups[index].transform;
        let mode = self
            .mode_of(state, &member)
            .ok_or_else(|| format!("No mode {} available for {connector}", member.mode))?
            .clone();

        self.remove_monitor_from(index, connector);
        let scale = if self.layout_mode == LayoutMode::Physical {
            1.0
        } else {
            mode.preferred_scale
        };
        self.groups.push(GroupDraft {
            monitors: vec![member],
            scale,
            transform,
            primary: false,
            x: at.0,
            y: at.1,
        });
        let new_index = self.groups.len() - 1;
        self.drop_empty_groups();
        self.dedupe_primary();
        self.normalize(state);
        Ok(new_index.min(self.groups.len() - 1))
    }

    /// Hand a monitor to a compositor client (`--for-lease-monitor`).
    pub fn lease(&mut self, state: &DisplayState, connector: &str) -> Result<()> {
        if state.monitor(connector).is_none() {
            return Err(format!("Monitor {connector} not found"));
        }
        if self.assignment(connector) == Assignment::Lease {
            return Ok(());
        }
        self.remove_from_everywhere(connector);
        self.leased.push(connector.to_string());
        self.after_removal(state)
    }

    /// Drive nothing on a monitor.
    pub fn disable(&mut self, state: &DisplayState, connector: &str) -> Result<()> {
        if state.monitor(connector).is_none() {
            return Err(format!("Monitor {connector} not found"));
        }
        if self.assignment(connector) == Assignment::Off {
            return Ok(());
        }
        self.remove_from_everywhere(connector);
        self.off.push(connector.to_string());
        self.after_removal(state)
    }

    /// Bring a leased or disabled monitor back as a standalone logical monitor.
    pub fn enable(
        &mut self,
        state: &DisplayState,
        connector: &str,
        at: (i32, i32),
    ) -> Result<usize> {
        let monitor = state
            .monitor(connector)
            .ok_or_else(|| format!("Monitor {connector} not found"))?;
        let mode = monitor
            .default_mode()
            .ok_or_else(|| format!("{connector} offers no mode"))?
            .clone();
        self.remove_from_everywhere(connector);
        let scale = if self.layout_mode == LayoutMode::Physical {
            1.0
        } else {
            mode.preferred_scale
        };
        self.groups.push(GroupDraft {
            monitors: vec![MonitorDraft {
                connector: connector.to_string(),
                mode: mode.name,
                color_mode: monitor.color_mode,
                rgb_range: monitor.rgb_range,
            }],
            scale,
            transform: Transform::Normal,
            primary: false,
            x: at.0,
            y: at.1,
        });
        let index = self.groups.len() - 1;
        self.normalize(state);
        self.dedupe_primary();
        Ok(index)
    }

    fn after_removal(&mut self, state: &DisplayState) -> Result<()> {
        self.drop_empty_groups();
        self.normalize(state);
        self.dedupe_primary();
        Ok(())
    }

    pub fn set_primary(&mut self, index: usize) {
        for (i, group) in self.groups.iter_mut().enumerate() {
            group.primary = i == index;
        }
    }

    pub fn set_scale(&mut self, index: usize, scale: f64) {
        if let Some(group) = self.groups.get_mut(index) {
            group.scale = scale;
        }
    }

    pub fn set_transform(&mut self, index: usize, transform: Transform) {
        if let Some(group) = self.groups.get_mut(index) {
            group.transform = transform;
        }
    }

    /// Pick another mode for a monitor. A superimposed monitor must keep the
    /// group's resolution, so the change is refused rather than left to validation.
    pub fn set_mode(
        &mut self,
        state: &DisplayState,
        connector: &str,
        mode_name: &str,
    ) -> Result<()> {
        let monitor = state
            .monitor(connector)
            .ok_or_else(|| format!("Monitor {connector} not found"))?;
        let mode = monitor
            .mode(mode_name)
            .ok_or_else(|| format!("No mode {mode_name} available for {connector}"))?
            .clone();
        if let Some(index) = self.group_of(connector) {
            let partners: Vec<&MonitorDraft> = self.groups[index]
                .monitors
                .iter()
                .filter(|m| m.connector != connector)
                .collect();
            for partner in &partners {
                if let Some(partner_mode) = self.mode_of(state, partner) {
                    if partner_mode.resolution() != mode.resolution() {
                        return Err(format!(
                            "{} shares a logical monitor with {}; both must use the same resolution. Unmirror first.",
                            monitor.title(),
                            partner.connector
                        ));
                    }
                }
            }
        }
        self.monitor_mut(connector)
            .ok_or_else(|| format!("{connector} is not in the layout"))?
            .mode = mode.name;
        if let Some(index) = self.group_of(connector) {
            self.repair_scale(state, index);
        }
        Ok(())
    }

    pub fn set_color_mode(&mut self, connector: &str, color_mode: ColorMode) {
        if let Some(draft) = self.monitor_mut(connector) {
            draft.color_mode = color_mode;
        }
    }

    pub fn set_rgb_range(&mut self, connector: &str, rgb_range: RgbRange) {
        if let Some(draft) = self.monitor_mut(connector) {
            draft.rgb_range = rgb_range;
        }
    }

    /// Switch layout mode, repairing scales mutter would reject afterwards
    /// (physical layout mode takes whole numbers only).
    pub fn set_layout_mode(&mut self, state: &DisplayState, mode: LayoutMode) {
        self.layout_mode = mode;
        for index in 0..self.groups.len() {
            self.repair_scale(state, index);
        }
    }

    /// Re-place every logical monitor so the layout has neither gaps nor overlaps,
    /// keeping the given order.
    pub fn auto_arrange(&mut self, state: &DisplayState, order: &[usize]) {
        let indices: Vec<usize> = order
            .iter()
            .copied()
            .filter(|i| *i < self.groups.len())
            .collect();
        let sizes: Vec<(i32, i32)> = indices
            .iter()
            .filter_map(|i| self.size_of(state, *i))
            .collect();
        for (index, rect) in indices.iter().zip(geometry::auto_arrange(&sizes)) {
            if let Some(group) = self.groups.get_mut(*index) {
                group.x = rect.x;
                group.y = rect.y;
            }
        }
    }

    /// Order for auto arrange that keeps the current rows and columns.
    pub fn arranged_order(&self, state: &DisplayState) -> Vec<usize> {
        let mut entries: Vec<(usize, Rect)> = self.rects(state);
        entries.sort_by(|a, b| {
            a.1.y
                .cmp(&b.1.y)
                .then(a.1.x.cmp(&b.1.x))
                .then(a.0.cmp(&b.0))
        });
        entries.iter().map(|(i, _)| *i).collect()
    }

    fn remove_monitor_from(&mut self, group: usize, connector: &str) {
        if let Some(group) = self.groups.get_mut(group) {
            group.monitors.retain(|m| m.connector != connector);
        }
    }

    fn remove_tray(&mut self, connector: &str) {
        self.leased.retain(|c| c != connector);
        self.off.retain(|c| c != connector);
    }

    fn remove_from_everywhere(&mut self, connector: &str) {
        for group in &mut self.groups {
            group.monitors.retain(|m| m.connector != connector);
        }
        self.remove_tray(connector);
    }

    fn drop_empty_groups(&mut self) {
        self.groups.retain(|g| !g.monitors.is_empty());
    }

    /// Mutter wants exactly one primary logical monitor; never let the draft
    /// drift away from that through a removal or a merge.
    fn dedupe_primary(&mut self) {
        let mut seen = false;
        for group in &mut self.groups {
            if group.primary {
                if seen {
                    group.primary = false;
                } else {
                    seen = true;
                }
            }
        }
        if !seen {
            if let Some(group) = self.groups.first_mut() {
                group.primary = true;
            }
        }
    }

    /// Order- and formatting-insensitive form, so undo, redo and re-reading the
    /// compositor state do not register as a change.
    pub fn canonical(&self) -> String {
        use std::fmt::Write;
        let mut out = format!("layout {}\n", self.layout_mode.cli());
        let mut groups: Vec<String> = self
            .groups
            .iter()
            .map(|g| {
                let mut members: Vec<String> = g
                    .monitors
                    .iter()
                    .map(|m| {
                        format!(
                            "{} {} {} {}",
                            m.connector,
                            m.mode,
                            m.color_mode.cli(),
                            m.rgb_range.cli()
                        )
                    })
                    .collect();
                members.sort();
                format!(
                    "group {} {} scale={} t={} primary={} [{}]",
                    g.x,
                    g.y,
                    format_scale(g.scale),
                    g.transform.cli(),
                    g.primary,
                    members.join(",")
                )
            })
            .collect();
        groups.sort();
        for group in groups {
            let _ = writeln!(out, "{group}");
        }
        let mut leased = self.leased.clone();
        leased.sort();
        let _ = writeln!(out, "leased {}", leased.join(","));
        let mut off = self.off.clone();
        off.sort();
        let _ = writeln!(out, "off {}", off.join(","));
        out
    }

    /// True once the draft differs from what the compositor is running now.
    pub fn changed(&self, state: &DisplayState) -> bool {
        self.canonical() != Draft::from_state(state).canonical()
    }

    /// The `gdctl set` command line this draft turns into.
    ///
    /// Flag order is fixed: global flags first, then one `-L` block per logical
    /// monitor, and inside a block the `-M` monitor options before the shared
    /// ones, because `gdctl`'s parser scopes options positionally.
    pub fn gdctl_argv(&self, state: &DisplayState, method: Method) -> Vec<String> {
        let mut argv = vec!["gdctl".to_string(), "set".to_string()];
        match method {
            Method::Temporary => {}
            Method::Persistent => argv.push("-P".into()),
            Method::Verify => argv.push("-V".into()),
        }
        if self.layout_mode != state.layout_mode && state.supports_layout_mode_change {
            argv.push("-l".into());
            argv.push(self.layout_mode.cli().to_string());
        }
        for connector in &self.leased {
            argv.push("-e".into());
            argv.push(connector.clone());
        }
        for group in &self.groups {
            argv.push("-L".into());
            for monitor in &group.monitors {
                argv.extend_from_slice(&[
                    "-M".to_string(),
                    monitor.connector.clone(),
                    "-m".to_string(),
                    monitor.mode.clone(),
                    "-c".to_string(),
                    monitor.color_mode.cli().to_string(),
                    "-r".to_string(),
                    monitor.rgb_range.cli().to_string(),
                ]);
            }
            argv.push("-s".into());
            argv.push(format_scale(group.scale));
            argv.push("-t".into());
            argv.push(group.transform.cli().to_string());
            if group.primary {
                argv.push("-p".into());
            }
            argv.extend_from_slice(&[
                "-x".to_string(),
                group.x.to_string(),
                "-y".to_string(),
                group.y.to_string(),
            ]);
        }
        argv
    }

    /// The same command, ready to show or copy into a shell.
    pub fn command_line(&self, state: &DisplayState, method: Method) -> String {
        self.gdctl_argv(state, method)
            .iter()
            .map(|arg| quote(arg))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Mode for a monitor joining a group at `resolution`: keep what it already used
/// when the resolution matches, otherwise the preferred mode at that resolution,
/// otherwise the fastest one.
fn pick_mirror_mode<'a>(
    monitor: &'a MonitorInfo,
    resolution: (i32, i32),
    keep: &str,
) -> Option<&'a ModeInfo> {
    let modes = monitor.modes_at(resolution);
    modes
        .iter()
        .find(|m| m.name == keep)
        .or_else(|| modes.iter().find(|m| m.is_preferred))
        .or_else(|| modes.first())
        .copied()
}

fn sorted_scales(scales: &[f64]) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    for scale in scales {
        if !out.iter().any(|s: &f64| (s - scale).abs() < 1e-9) {
            out.push(*scale);
        }
    }
    out.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    out
}

fn distance(a: f64, b: f64) -> f64 {
    (a - b).abs()
}

/// Shell-quote an argv element only when it needs it, so the previewed command
/// can be pasted straight into a terminal.
fn quote(arg: &str) -> String {
    if !arg.is_empty()
        && arg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '@' | '+' | '-' | ':'))
    {
        arg.to_string()
    } else {
        format!("'{}'", arg.replace('\'', r"'\''"))
    }
}

/// Connector order for labels and command lines: case-insensitive, so `eDP-1`
/// is not filed after every uppercase name.
fn by_connector(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase())
}
