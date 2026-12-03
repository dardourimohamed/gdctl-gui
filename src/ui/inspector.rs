//! The inspector: every option `gdctl` offers for the selected logical monitor
//! and for each monitor in it.

use crate::backend::Backend;
use crate::model::draft::format_scale;
use crate::model::state::{RgbRange, Transform};
use crate::ui::{action_row, app::App, chip, combo_row, info_row, switch_row};
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;

impl App {
    pub fn rebuild_inspector(&self) {
        let page = adw::PreferencesPage::new();
        let session = self.session.borrow();
        let Some(index) = session.group_of_selected() else {
            drop(session);
            let status = adw::StatusPage::new();
            status.set_icon_name(Some("preferences-desktop-display-symbolic"));
            status.set_title("No logical monitor selected");
            status.set_description(Some("Pick one on the canvas or in the list on the left."));
            self.inspector.set_child(Some(&status));
            return;
        };

        let group = &session.draft.groups[index];
        let label = session.draft.label(&session.state, index);

        let monitor_group = adw::PreferencesGroup::builder()
            .title(label)
            .description("A logical monitor is one desktop: monitors superimposed here share its scale and position.")
            .build();
        monitor_group.add(&switch_row(
            "Primary",
            Some("Where new windows open."),
            group.primary,
            {
                let me = self.me_handle();
                move |active| {
                    let Some(app) = me.upgrade() else { return };
                    app.edit(move |session| {
                        if active {
                            session.draft.set_primary(index);
                        }
                    });
                }
            },
        ));
        monitor_group.add(&self.scale_row(index));
        monitor_group.add(&self.transform_row(index));
        monitor_group.add(&self.position_row(index));
        match session.draft.rect(&session.state, index) {
            Some(rect) => monitor_group.add(&info_row(
                "Logical size",
                &format!("{} × {} px", rect.w, rect.h),
            )),
            None => monitor_group.add(&info_row("Logical size", "unknown, no usable mode")),
        }
        if group.is_shared() {
            monitor_group.add(&action_row(
                "Separate the mirrors",
                Some("Each monitor gets its own logical monitor again."),
                "Separate",
                {
                    let me = self.me_handle();
                    move || {
                        if let Some(app) = me.upgrade() {
                            app.separate_group(index);
                        }
                    }
                },
            ));
        }
        for (other, other_label) in session
            .draft
            .groups
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != index)
            .map(|(other, _)| (other, session.draft.label(&session.state, other)))
        {
            monitor_group.add(&action_row(
                &format!("Mirror onto {other_label}"),
                Some("Superimpose this monitor on that one; both show the same desktop."),
                "Mirror",
                {
                    let me = self.me_handle();
                    move || {
                        if let Some(app) = me.upgrade() {
                            app.mirror_group(index, other);
                        }
                    }
                },
            ));
        }
        monitor_group.add(&action_row(
            "Switch off",
            Some("Stop driving these monitors; the lease tray hands one to a client instead."),
            "Off",
            {
                let me = self.me_handle();
                move || {
                    if let Some(app) = me.upgrade() {
                        app.turn_off_group(index);
                    }
                }
            },
        ));
        if group.monitors.len() == 1 {
            let connector = group.monitors[0].connector.clone();
            monitor_group.add(&action_row(
                "Lease to a client",
                Some("A compositor client (a VM, looking glass) drives this monitor directly."),
                "Lease",
                {
                    let me = self.me_handle();
                    move || {
                        let connector = connector.clone();
                        if let Some(app) = me.upgrade() {
                            app.edit(move |session| {
                                let _ = session.draft.lease(&session.state, &connector);
                            });
                        }
                    }
                },
            ));
        }
        page.add(&monitor_group);

        let monitors = adw::PreferencesGroup::builder()
            .title("Monitors")
            .description("Mode, colour and backlight of each panel, as gdctl set --monitor and gdctl prefs offer them.")
            .build();
        for monitor in group.monitors.clone() {
            monitors.add(&self.monitor_expander(index, &monitor.connector));
        }
        page.add(&monitors);
        drop(session);

        self.inspector.set_child(Some(&page));
    }

    fn scale_row(&self, index: usize) -> adw::ComboRow {
        let session = self.session.borrow();
        let allowed = session.draft.allowed_scales(&session.state, index);
        let current = session.draft.groups[index].scale;
        let labels: Vec<String> = allowed
            .iter()
            .map(|scale| {
                let kind = if (scale - scale.round()).abs() < 1e-9 {
                    "whole"
                } else {
                    "fractional"
                };
                format!("{}  ·  {kind}", format_scale(*scale))
            })
            .collect();
        let selected = allowed.iter().position(|s| *s == current);
        drop(session);
        let me = self.me_handle();
        combo_row(
            "Scale",
            Some("Fractional scales need every monitor of the group to offer them."),
            &labels,
            selected,
            move |choice| {
                let Some(app) = me.upgrade() else { return };
                let allowed = app
                    .session
                    .borrow()
                    .draft
                    .allowed_scales(&app.session.borrow().state, index);
                let Some(scale) = allowed.get(choice).copied() else {
                    return;
                };
                app.edit(move |session| session.draft.set_scale(index, scale));
            },
        )
    }

    fn transform_row(&self, index: usize) -> adw::ComboRow {
        let labels: Vec<String> = Transform::ALL
            .iter()
            .map(|t| t.label().to_string())
            .collect();
        let current = self.session.borrow().draft.groups[index].transform;
        let selected = Transform::ALL.iter().position(|t| *t == current);
        let me = self.me_handle();
        combo_row(
            "Orientation",
            Some("Rotated panels take their size from the rotated bounds."),
            &labels,
            selected,
            move |choice| {
                let Some(app) = me.upgrade() else { return };
                let Some(transform) = Transform::ALL.get(choice).copied() else {
                    return;
                };
                app.edit(move |session| session.draft.set_transform(index, transform));
            },
        )
    }

    fn position_row(&self, index: usize) -> adw::ActionRow {
        let session = self.session.borrow();
        let rect = session.draft.rect(&session.state, index);
        let (x, y) = rect.map(|r| (r.x, r.y)).unwrap_or((0, 0));
        drop(session);
        let row = adw::ActionRow::builder()
            .title("Position")
            .subtitle("Top-left corner in the logical layout; drag the card on the canvas instead.")
            .build();
        for (label, value, dx, dy) in [("X", x, true, false), ("Y", y, false, true)] {
            let spin = gtk::SpinButton::with_range(-16384.0, 16384.0, 1.0);
            spin.set_value(value as f64);
            spin.set_width_chars(6);
            spin.set_valign(gtk::Align::Center);
            spin.set_tooltip_text(Some(label));
            let me = self.me_handle();
            spin.connect_value_changed(move |spin| {
                let Some(app) = me.upgrade() else { return };
                let value = spin.value() as i32;
                let (x, y) = match app
                    .session
                    .borrow()
                    .draft
                    .rect(&app.session.borrow().state, index)
                {
                    Some(rect) => (rect.x, rect.y),
                    None => (0, 0),
                };
                let (x, y) = if dx {
                    (value, y)
                } else if dy {
                    (x, value)
                } else {
                    (value, value)
                };
                app.edit(move |session| {
                    session.draft.move_group(&session.state, index, x, y);
                });
            });
            row.add_suffix(&spin);
        }
        row
    }

    /// Mode, colour depth, RGB range, backlight and the facts about one panel.
    fn monitor_expander(&self, _index: usize, connector: &str) -> adw::ExpanderRow {
        let session = self.session.borrow();
        let Some(info) = session.state.monitor(connector) else {
            return adw::ExpanderRow::builder().title(connector).build();
        };
        let Some(draft) = session
            .draft
            .monitors()
            .into_iter()
            .find(|m| m.connector == connector)
        else {
            return adw::ExpanderRow::builder().title(connector).build();
        };
        let row = adw::ExpanderRow::builder()
            .title(info.title())
            .subtitle(format!(
                "{connector} · {}",
                info.mode(&draft.mode)
                    .map(|m| m.summary())
                    .unwrap_or_else(|| "no mode".into())
            ))
            .build();

        // Mode: resolutions first, refresh rates inside, as gdctl's mode names read.
        let modes = adw::ExpanderRow::builder()
            .title("Mode")
            .subtitle("Resolution, refresh rate and variable refresh rate.")
            .build();
        let keep = draft.mode.clone();
        let mut first: Option<gtk::CheckButton> = None;
        for resolution in info.resolutions() {
            let modes_at = info.modes_at(resolution);
            let inner = adw::ExpanderRow::builder()
                .title(format!("{} × {}", resolution.0, resolution.1))
                .subtitle(format!(
                    "{} refresh rate{}",
                    modes_at.len(),
                    if modes_at.len() == 1 { "" } else { "s" }
                ))
                .build();
            for mode in modes_at {
                let choice = adw::ActionRow::builder()
                    .title(mode.refresh_label())
                    .build();
                if mode.vrr {
                    choice.add_suffix(&chip("variable refresh", "chip-ok"));
                }
                if mode.is_preferred {
                    choice.add_suffix(&chip("preferred", "chip-dim"));
                }
                if mode.name == keep {
                    choice.add_suffix(&chip("in use", "chip"));
                }
                let radio = gtk::CheckButton::new();
                radio.set_active(mode.name == keep);
                if let Some(first) = first.as_ref() {
                    radio.set_group(Some(first));
                } else {
                    first = Some(radio.clone());
                }
                let me = self.me_handle();
                let name = mode.name.clone();
                let connector = connector.to_string();
                radio.connect_toggled(move |radio| {
                    if !radio.is_active() {
                        return;
                    }
                    let Some(app) = me.upgrade() else { return };
                    let name = name.clone();
                    let connector = connector.clone();
                    let shown = me.clone();
                    app.edit(move |session| {
                        if let Err(e) = session.draft.set_mode(&session.state, &connector, &name) {
                            if let Some(app) = shown.upgrade() {
                                app.toast(&e, true);
                            }
                        }
                    });
                });
                choice.add_suffix(&radio);
                inner.add_row(&choice);
            }
            modes.add_row(&inner);
        }
        row.add_row(&modes);

        let supported = info.supported_color_modes();
        if supported.len() > 1 {
            let labels: Vec<String> = supported.iter().map(|m| m.label().to_string()).collect();
            let selected = supported.iter().position(|m| *m == draft.color_mode);
            let me = self.me_handle();
            let connector = connector.to_string();
            row.add_row(&combo_row(
                "Color mode",
                None,
                &labels,
                selected,
                move |choice| {
                    let Some(app) = me.upgrade() else { return };
                    let Some(mode) = supported.get(choice).copied() else {
                        return;
                    };
                    let connector = connector.clone();
                    app.edit(move |session| session.draft.set_color_mode(&connector, mode));
                },
            ));
        }
        let ranges = [RgbRange::Auto, RgbRange::Full, RgbRange::Limited];
        let labels: Vec<String> = ranges.iter().map(|r| r.label().to_string()).collect();
        let selected = ranges.iter().position(|r| *r == draft.rgb_range);
        let me = self.me_handle();
        let connector = connector.to_string();
        let rgb_connector = connector.clone();
        row.add_row(&combo_row(
            "RGB range",
            Some("Limited matches consumer video; full uses the whole range."),
            &labels,
            selected,
            move |choice| {
                let Some(app) = me.upgrade() else { return };
                let Some(range) = ranges.get(choice).copied() else {
                    return;
                };
                let connector = rgb_connector.clone();
                app.edit(move |session| session.draft.set_rgb_range(&connector, range));
            },
        ));

        if let Some(backlight) = info.backlight.clone() {
            let bl = adw::ActionRow::builder()
                .title("Backlight")
                .subtitle(format!(
                    "Applied immediately, as gdctl prefs does. Now {} of {}.",
                    backlight.value, backlight.max
                ))
                .build();
            let scale = gtk::Scale::builder()
                .orientation(gtk::Orientation::Horizontal)
                .digits(0)
                .hexpand(true)
                .valign(gtk::Align::Center)
                .build();
            scale.set_range(backlight.min as f64, backlight.max as f64);
            scale.set_value(backlight.value as f64);
            if backlight.max > backlight.min + 4 {
                scale.add_mark(backlight.min as f64, gtk::PositionType::Bottom, Some("min"));
                scale.add_mark(backlight.max as f64, gtk::PositionType::Bottom, Some("max"));
            }
            let me = self.me_handle();
            let bl_connector = connector.clone();
            scale.connect_value_changed(move |scale| {
                let Some(app) = me.upgrade() else { return };
                let value = scale.value() as i32;
                if let Err(e) = app.backend.set_backlight(&bl_connector, value) {
                    app.toast(&e.to_string(), true);
                }
            });
            bl.add_suffix(&scale);
            bl.set_activatable_widget(Some(&scale));
            if !backlight.active {
                bl.add_suffix(&chip("backlight unavailable", "chip-dim"));
            }
            row.add_row(&bl);
        }

        row.add_row(&info_row("Connector", &connector));
        if !info.hw_label().is_empty() {
            row.add_row(&info_row("Hardware", &info.hw_label()));
        }
        if let (Some(min), Some(max)) = (info.min_refresh, info.max_refresh) {
            row.add_row(&info_row("Refresh rates", &format!("{min}–{max} Hz")));
        }
        row.add_row(&info_row(
            "Scales offered",
            &info
                .modes
                .iter()
                .flat_map(|m| m.supported_scales.clone())
                .fold(vec![1.0f64], |mut acc, s| {
                    if !acc.contains(&s) {
                        acc.push(s);
                    }
                    acc
                })
                .iter()
                .map(|s| format_scale(*s))
                .collect::<Vec<_>>()
                .join("  "),
        ));
        row
    }
}
