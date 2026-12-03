//! GTK 4 / libadwaita front end.
//!
//! [`App`](app::App) is the single owner of the widget tree and of the session
//! (state, draft, undo history). Each section file — canvas, sidebar, inspector,
//! pages — adds its own `impl App` block with the code that builds and refreshes
//! that section, so no plumbing type is needed to pass widgets around.

pub mod app;
pub mod canvas;
pub mod inspector;
pub mod pages;
pub mod sidebar;

use crate::model::draft::Draft;
use crate::model::state::DisplayState;
use crate::model::validate::Issue;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use std::rc::Rc;

/// What the user is working on right now.
pub struct Session {
    /// The configuration the compositor is running.
    pub state: DisplayState,
    /// The configuration being built.
    pub draft: Draft,
    /// Issues found in `draft` during the last refresh.
    pub issues: Vec<Issue>,
    /// Logical monitor the inspector describes.
    pub selected: Option<usize>,
    /// Undo history: `history[0]` is what was running when the session opened.
    pub history: Vec<Draft>,
    pub history_index: usize,
}

impl Session {
    pub fn new(state: DisplayState) -> Session {
        let draft = Draft::from_state(&state);
        let history = vec![draft.clone()];
        let selected = draft.groups.iter().position(|g| g.primary);
        Session {
            state,
            draft,
            issues: Vec::new(),
            selected,
            history,
            history_index: 0,
        }
    }

    /// Record the draft as a new undo step, dropping any redo branch.
    pub fn commit(&mut self) {
        self.history.truncate(self.history_index + 1);
        if self.history.last().is_some_and(|last| *last == self.draft) {
            return;
        }
        self.history.push(self.draft.clone());
        self.history_index = self.history.len() - 1;
        if self.history.len() > 60 {
            self.history.remove(0);
            self.history_index -= 1;
        }
    }

    pub fn can_undo(&self) -> bool {
        self.history_index > 0
    }

    pub fn can_redo(&self) -> bool {
        self.history_index + 1 < self.history.len()
    }

    pub fn undo(&mut self) {
        if self.can_undo() {
            self.history_index -= 1;
            self.draft = self.history[self.history_index].clone();
        }
    }

    pub fn redo(&mut self) {
        if self.can_redo() {
            self.history_index += 1;
            self.draft = self.history[self.history_index].clone();
        }
    }

    /// Forget the draft: start again from what the compositor is running.
    pub fn reset(&mut self) {
        self.draft = Draft::from_state(&self.state);
        self.commit();
    }

    pub fn group_of_selected(&self) -> Option<usize> {
        self.selected.filter(|i| *i < self.draft.groups.len())
    }
}

/// One entry of a drag: the connector being carried.
pub const DRAG_TYPE: glib::Type = glib::Type::STRING;

pub fn drag_payload(connector: &str) -> gdk::ContentProvider {
    gdk::ContentProvider::for_value(&glib::Value::from(connector))
}

pub fn dropped_connector(value: &glib::Value) -> Option<String> {
    value.get::<String>().ok().filter(|c| !c.is_empty())
}

pub fn toast(parent: &adw::ToastOverlay, text: &str, error: bool) {
    let toast = adw::Toast::new(text);
    toast.set_timeout(if error { 0 } else { 4 });
    if error {
        toast.set_priority(adw::ToastPriority::High);
    }
    parent.add_toast(toast);
}

/// Small rounded label used for status text.
pub fn chip(text: &str, css: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class("chip");
    label.add_css_class(css);
    label
}

/// A read-only row of facts.
pub fn info_row(title: &str, value: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(title).build();
    let label = gtk::Label::new(Some(value));
    label.add_css_class("dim-label");
    label.set_selectable(true);
    row.add_suffix(&label);
    row
}

/// A row of choices. `on_change` receives the index chosen.
pub fn combo_row(
    title: &str,
    subtitle: Option<&str>,
    labels: &[String],
    selected: Option<usize>,
    on_change: impl Fn(usize) + 'static,
) -> adw::ComboRow {
    let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
    let row = adw::ComboRow::builder()
        .title(title)
        .model(&gtk::StringList::new(&refs))
        .build();
    if let Some(subtitle) = subtitle {
        row.set_subtitle(subtitle);
    }
    match selected {
        Some(index) => row.set_selected(index as u32),
        None => row.set_selected(0),
    }
    row.set_use_markup(true);
    row.connect_selected_notify(move |row| on_change(row.selected() as usize));
    row
}

/// A toggle row.
pub fn switch_row(
    title: &str,
    subtitle: Option<&str>,
    active: bool,
    on_toggle: impl Fn(bool) + 'static,
) -> adw::SwitchRow {
    let row = adw::SwitchRow::builder()
        .title(title)
        .active(active)
        .build();
    if let Some(subtitle) = subtitle {
        row.set_subtitle(subtitle);
    }
    row.connect_active_notify(move |row| on_toggle(row.is_active()));
    row
}

/// A row whose action is a button on the right.
pub fn action_row(
    title: &str,
    subtitle: Option<&str>,
    button_label: &str,
    f: impl Fn() + 'static,
) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(title).build();
    if let Some(subtitle) = subtitle {
        row.set_subtitle(subtitle);
    }
    let button = gtk::Button::with_label(button_label);
    button.set_valign(gtk::Align::Center);
    button.connect_clicked(move |_| f());
    row.add_suffix(&button);
    row
}

/// Menu shown by a right click: plain buttons, no action group needed.
pub fn menu_popover(items: Vec<(String, Rc<dyn Fn()>)>) -> gtk::Popover {
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 0);
    for (label, f) in items {
        let button = gtk::Button::with_label(&label);
        button.set_hexpand(true);
        button.set_halign(gtk::Align::Fill);
        button.add_css_class("flat");
        button.connect_clicked(move |_| f());
        box_.append(&button);
    }
    let popover = gtk::Popover::new();
    popover.set_child(Some(&box_));
    popover.set_has_arrow(false);
    popover
}

/// Drag-and-drop target accepting a connector name.
pub fn drop_target(on_drop: impl Fn(String, f64, f64) -> bool + 'static) -> gtk::DropTarget {
    let target = gtk::DropTarget::builder()
        .actions(gdk::DragAction::MOVE)
        .build();
    target.set_types(&[DRAG_TYPE]);
    target.connect_drop(move |_target, value, x, y| match dropped_connector(value) {
        Some(connector) => on_drop(connector, x, y),
        None => false,
    });
    target
}

/// Drag handle carrying one connector.
pub fn drag_source(connector: &str) -> gtk::DragSource {
    let source = gtk::DragSource::builder()
        .actions(gdk::DragAction::MOVE)
        .build();
    let payload = connector.to_string();
    source.connect_prepare(move |_, _, _| Some(drag_payload(&payload)));
    source
}

/// Logical size of a tile, as shown on the canvas and in the list.
pub fn format_size(width: i32, height: i32) -> String {
    format!("{width} × {height}")
}
