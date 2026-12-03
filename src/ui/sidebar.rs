//! The left column: every monitor, what it is doing, and the off / lease trays.

use crate::model::state::Assignment;
use crate::ui::{app::App, chip, drag_source, drop_target};
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;

impl App {
    pub fn rebuild_sidebar(&self) {
        let session = self.session.borrow();
        let box_ = gtk::Box::new(gtk::Orientation::Vertical, 0);

        let groups = adw::PreferencesGroup::builder()
            .title("Logical monitors")
            .build();
        if session.draft.groups.is_empty() {
            groups.add(&empty_row(
                "Nothing is driven yet",
                "Turn a monitor on below, or drop one on the canvas.",
            ));
        }
        for (index, group) in session.draft.groups.iter().enumerate() {
            let label = session.draft.label(&session.state, index);
            let facts = match session.draft.rect(&session.state, index) {
                Some(rect) => format!(
                    "{} · scale {} · {}",
                    crate::ui::format_size(rect.w, rect.h),
                    crate::model::draft::format_scale(group.scale),
                    group.transform.label()
                ),
                None => "mode missing".to_string(),
            };
            let row = adw::ExpanderRow::builder()
                .title(if group.primary {
                    format!("{label}  ·  primary")
                } else {
                    label.clone()
                })
                .subtitle(facts)
                .build();
            if Some(index) == session.selected {
                row.add_css_class("accent");
            }
            for monitor in &group.monitors {
                row.add_row(&self.monitor_row(&session, &monitor.connector, index));
            }
            row.add_controller(self.tile_drop_target(index));
            groups.add(&row);
        }
        box_.append(&section(groups));

        let off = adw::PreferencesGroup::builder()
            .title("Off")
            .header_suffix(&gtk::Label::new(Some(
                "drop a monitor here to switch it off",
            )))
            .build();
        for connector in &session.draft.off {
            off.add(&self.off_row(&session, connector));
        }
        if session.draft.off.is_empty() {
            off.add(&empty_row("No monitor is off", ""));
        }
        let off_box = section(off);
        off_box.add_controller(self.tray_drop_target(Tray::Off));
        box_.append(&off_box);

        if !session.draft.leased.is_empty() {
            let leased = adw::PreferencesGroup::builder()
                .title("Leased to a client")
                .header_suffix(&gtk::Label::new(Some("compositor does not drive these")))
                .build();
            for connector in &session.draft.leased {
                leased.add(&self.leased_row(&session, connector));
            }
            let leased_box = section(leased);
            leased_box.add_controller(self.tray_drop_target(Tray::Lease));
            box_.append(&leased_box);
        }

        self.sidebar.set_child(Some(&box_));
    }

    /// One monitor inside a logical monitor.
    fn monitor_row(
        &self,
        session: &crate::ui::Session,
        connector: &str,
        group: usize,
    ) -> adw::ActionRow {
        let info = session.state.monitor(connector);
        let title = info
            .map(|m| m.title())
            .unwrap_or_else(|| connector.to_string());
        let row = adw::ActionRow::builder().title(title).build();
        if let Some(info) = info {
            let monitor = session
                .draft
                .monitors()
                .into_iter()
                .find(|m| m.connector == connector);
            let summary = monitor
                .and_then(|m| info.mode(&m.mode))
                .map(|m| m.summary())
                .unwrap_or_else(|| "no mode".to_string());
            row.set_subtitle(&summary);
            if info.is_builtin {
                row.add_suffix(&chip("built in", "chip-dim"));
            }
        }
        match session.draft.assignment(connector) {
            Assignment::Group(_) if session.draft.groups[group].monitors.len() > 1 => {
                row.add_suffix(&chip("mirrored", "chip"));
            }
            Assignment::Group(_) => {
                row.add_suffix(&chip("standalone", "chip-dim"));
            }
            _ => {}
        }
        let select = gtk::Button::from_icon_name("go-jump-symbolic");
        select.set_tooltip_text(Some("Inspect this logical monitor"));
        let me = self.me.borrow().clone();
        select.connect_clicked(move |_| {
            if let Some(app) = me.upgrade() {
                app.select(group);
            }
        });
        row.add_suffix(&select);
        let handle = gtk::Image::from_icon_name("application-x-generic-symbolic");
        handle.set_tooltip_text(Some(
            "Drag onto another monitor to mirror, or onto a tray to switch off",
        ));
        handle.add_controller(drag_source(connector));
        row.add_suffix(&handle);
        row
    }

    fn off_row(&self, session: &crate::ui::Session, connector: &str) -> adw::ActionRow {
        let info = session.state.monitor(connector);
        let row = adw::ActionRow::builder()
            .title(
                info.map(|m| m.title())
                    .unwrap_or_else(|| connector.to_string()),
            )
            .subtitle(format!("{connector} · off"))
            .build();
        row.add_suffix(&chip("off", "chip-dim"));
        row.add_suffix(&turn_on_button(connector, self));
        add_drag_handle(&row, connector);
        row
    }

    fn leased_row(&self, session: &crate::ui::Session, connector: &str) -> adw::ActionRow {
        let info = session.state.monitor(connector);
        let row = adw::ActionRow::builder()
            .title(
                info.map(|m| m.title())
                    .unwrap_or_else(|| connector.to_string()),
            )
            .subtitle(format!("{connector} · driven by a client"))
            .build();
        row.add_suffix(&chip("leased", "chip-warn"));
        let back = gtk::Button::with_label("Take back");
        let me = self.me.borrow().clone();
        let restore = connector.to_string();
        back.connect_clicked(move |_| {
            let connector = restore.clone();
            if let Some(app) = me.upgrade() {
                app.edit(|session| {
                    let _ = session.draft.disable(&session.state, &connector);
                });
            }
        });
        row.add_suffix(&back);
        add_drag_handle(&row, connector);
        row
    }

    fn tray_drop_target(&self, tray: Tray) -> gtk::DropTarget {
        let me = self.me.borrow().clone();
        drop_target(move |connector, _, _| {
            let Some(app) = me.upgrade() else {
                return false;
            };
            let connector = connector.clone();
            let mut error = None;
            app.edit(|session| match tray {
                Tray::Off => {
                    if let Err(e) = session.draft.disable(&session.state, &connector) {
                        error = Some(e);
                    }
                }
                Tray::Lease => {
                    if let Err(e) = session.draft.lease(&session.state, &connector) {
                        error = Some(e);
                    }
                }
            });
            if let Some(e) = error {
                app.toast(&e, true);
                false
            } else {
                true
            }
        })
    }
}

#[derive(Clone, Copy)]
enum Tray {
    Off,
    Lease,
}

fn turn_on_button(connector: &str, app: &App) -> gtk::Button {
    let button = gtk::Button::with_label("Turn on");
    let me = app.me_handle();
    let connector = connector.to_string();
    button.connect_clicked(move |_| {
        let connector = connector.clone();
        if let Some(app) = me.upgrade() {
            app.turn_on(&connector);
        }
    });
    button
}

fn add_drag_handle(row: &adw::ActionRow, connector: &str) {
    let handle = gtk::Image::from_icon_name("application-x-generic-symbolic");
    handle.set_tooltip_text(Some("Drag onto the canvas or onto another monitor"));
    handle.add_controller(drag_source(connector));
    row.add_suffix(&handle);
}

fn section(group: adw::PreferencesGroup) -> gtk::Box {
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 0);
    box_.append(&group);
    box_.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    box_
}

fn empty_row(title: &str, description: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(title).build();
    if !description.is_empty() {
        row.set_subtitle(description);
    }
    row.add_css_class("dim-label");
    row
}
