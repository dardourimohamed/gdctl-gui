//! The layout canvas: monitor tiles, snapping guides, drag to place, drop to merge.

use crate::model::draft::format_scale;
use crate::model::geometry::{self, Axis, Guide, Rect};
use crate::model::state::LayoutMode;
use crate::ui::{app::App, chip, drag_source, drop_target, format_size};
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use std::cell::RefCell;
use std::rc::Rc;

/// Where a drag started, so the pointer delta can become a layout position.
struct Drag {
    start: (i32, i32),
    proposed: (i32, i32),
}

impl App {
    pub fn build_layout_page(&self) {
        let sidebar_scroll = gtk::ScrolledWindow::new();
        sidebar_scroll.set_child(Some(&self.sidebar));
        sidebar_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        sidebar_scroll.set_size_request(300, -1);

        let canvas_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
        canvas_box.append(&self.canvas_bar);
        self.canvas
            .set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
        self.canvas.set_vexpand(true);
        canvas_box.append(&self.canvas);

        self.inspector
            .set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        self.inspector.set_size_request(390, -1);

        let page = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        page.append(&sidebar_scroll);
        page.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        page.append(&canvas_box);
        page.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        page.append(&self.inspector);

        let keys = gtk::EventControllerKey::new();
        let me = self.me_handle();
        keys.connect_key_pressed(move |_, key, _, mods| {
            let step = if mods.contains(gdk::ModifierType::SHIFT_MASK) {
                10
            } else {
                1
            };
            let delta = match key {
                gdk::Key::Left => (-step, 0),
                gdk::Key::Right => (step, 0),
                gdk::Key::Up => (0, -step),
                gdk::Key::Down => (0, step),
                _ => return glib::Propagation::Proceed,
            };
            if let Some(app) = me.upgrade() {
                app.nudge(delta.0, delta.1);
            }
            glib::Propagation::Proceed
        });
        page.add_controller(keys);

        let tile_page = self.stack.add_titled(&page, Some("layout"), "Layout");
        tile_page.set_icon_name("view-grid-symbolic");
    }

    /// The controls that act on the whole layout: mode, arranging, zoom.
    pub fn build_canvas_bar(&self) {
        let bar = &self.canvas_bar;
        bar.set_margin_start(8);
        bar.set_margin_end(8);
        bar.set_margin_top(6);
        bar.set_margin_bottom(6);

        let modes =
            gtk::StringList::new(&[LayoutMode::Logical.label(), LayoutMode::Physical.label()]);
        let row = gtk::DropDown::builder().model(&modes).build();
        row.set_tooltip_text(Some(LayoutMode::Logical.hint()));
        let me = self.me_handle();
        row.connect_selected_notify(move |row| {
            let Some(app) = me.upgrade() else { return };
            let mode = match row.selected() {
                1 => LayoutMode::Physical,
                _ => LayoutMode::Logical,
            };
            app.edit(move |session| session.draft.set_layout_mode(&session.state, mode));
        });
        *self.layout_mode_row.borrow_mut() = Some(row.clone());
        bar.append(&row);

        let arrange = gtk::Button::with_label("Arrange");
        arrange.set_tooltip_text(Some(
            "Re-place the logical monitors with no gaps and no overlaps (Ctrl+F)",
        ));
        let me = self.me_handle();
        arrange.connect_clicked(move |_| {
            if let Some(app) = me.upgrade() {
                app.arrange_visible();
            }
        });
        bar.append(&arrange);

        bar.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        bar.append(&zoom_button("zoom-out-symbolic", "Zoom out", -1));
        bar.append(&self.zoom_label);
        bar.append(&zoom_button("zoom-in-symbolic", "Zoom in", 1));
    }

    /// Rebuild the tiles from the draft.
    pub fn rebuild_canvas(&self) {
        self.tiles.borrow_mut().clear();
        *self.guide_area.borrow_mut() = None;
        *self.guides.borrow_mut() = Vec::new();

        let session = self.session.borrow();
        if let Some(row) = self.layout_mode_row.borrow().as_ref() {
            row.set_selected(if session.draft.layout_mode == LayoutMode::Physical {
                1
            } else {
                0
            });
            row.set_sensitive(session.state.supports_layout_mode_change);
            row.set_tooltip_text(Some(session.draft.layout_mode.hint()));
        }
        if session.draft.groups.is_empty() {
            drop(session);
            self.canvas.set_child(Some(&self.empty_canvas()));
            return;
        }
        let rects = session.draft.rects(&session.state);
        let labels: Vec<(usize, String)> = (0..session.draft.groups.len())
            .map(|index| (index, session.draft.label(&session.state, index)))
            .collect();
        drop(session);
        if rects.is_empty() {
            self.canvas.set_child(Some(&self.empty_canvas()));
            return;
        }

        let (min_x, min_y, width, height) =
            geometry::bounding_box(&rects.iter().map(|(_, rect)| *rect).collect::<Vec<_>>());
        self.canvas_origin.set((min_x, min_y));
        let zoom = self.zoom.get();
        let size = (
            (width as f64 * zoom) as i32 + 32,
            (height as f64 * zoom) as i32 + 32,
        );

        let layout = gtk::Fixed::new();
        layout.set_size_request(size.0, size.1);
        for (index, rect) in &rects {
            let tile = self.tile(*index, *rect, &labels);
            layout.put(
                &tile,
                (rect.x - min_x) as f64 * zoom + 16.0,
                (rect.y - min_y) as f64 * zoom + 16.0,
            );
            self.tiles.borrow_mut().push((*index, tile));
        }
        layout.add_controller(self.canvas_drop_target());

        let area = gtk::DrawingArea::new();
        area.set_can_target(false);
        area.set_size_request(size.0, size.1);
        let me = self.me_handle();
        area.set_draw_func(move |_, cr, _, _| {
            let Some(app) = me.upgrade() else { return };
            let guides = app.guides.borrow().clone();
            if guides.is_empty() {
                return;
            }
            let zoom = app.zoom.get();
            let (min_x, min_y) = app.canvas_origin.get();
            // Snap guides are a canvas affordance, so they carry their own
            // colour rather than borrowing the theme's text colour.
            cr.set_source_rgba(0.35, 0.60, 1.0, 0.85);
            cr.set_line_width(1.0);
            for guide in guides {
                match guide {
                    Guide::Vertical(x) => {
                        let x = (x - min_x) as f64 * zoom + 16.0;
                        cr.move_to(x, 0.0);
                        cr.line_to(x, size.1 as f64);
                    }
                    Guide::Horizontal(y) => {
                        let y = (y - min_y) as f64 * zoom + 16.0;
                        cr.move_to(0.0, y);
                        cr.line_to(size.0 as f64, y);
                    }
                }
                let _ = cr.stroke();
            }
        });
        layout.put(&area, 0.0, 0.0);
        *self.guide_area.borrow_mut() = Some(area);

        self.zoom_label
            .set_label(&format!("{} %", (zoom * 100.0).round()));
        self.canvas.set_child(Some(&layout));
        self.paint_selection();
    }

    fn paint_selection(&self) {
        let selected = self.selection();
        for (index, tile) in self.tiles.borrow().iter() {
            if Some(*index) == selected {
                tile.add_css_class("tile-selected");
            } else {
                tile.remove_css_class("tile-selected");
            }
        }
    }

    /// One logical monitor: a card whose size is its logical resolution.
    fn tile(&self, index: usize, rect: Rect, labels: &[(usize, String)]) -> adw::Bin {
        let session = self.session.borrow();
        let group = &session.draft.groups[index];
        let zoom = self.zoom.get();

        let content = gtk::Box::new(gtk::Orientation::Vertical, 4);
        content.set_margin_start(8);
        content.set_margin_end(8);
        content.set_margin_top(6);
        content.set_margin_bottom(6);

        let head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let title = gtk::Label::new(Some(
            &labels
                .iter()
                .find(|(i, _)| *i == index)
                .map(|(_, label)| label.clone())
                .unwrap_or_default(),
        ));
        title.add_css_class("heading");
        title.set_ellipsize(pango::EllipsizeMode::End);
        title.set_xalign(0.0);
        title.set_hexpand(true);
        head.append(&title);
        if group.primary {
            head.append(&chip("primary", "chip-ok"));
        }
        if group.is_shared() {
            head.append(&chip(&format!("{} mirrored", group.monitors.len()), "chip"));
        }
        content.append(&head);

        for monitor in &group.monitors {
            let Some(info) = session.state.monitor(&monitor.connector) else {
                content.append(&chip(&format!("{} missing", monitor.connector), "chip-err"));
                continue;
            };
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
            let name = gtk::Label::new(Some(&info.title()));
            name.set_ellipsize(pango::EllipsizeMode::End);
            name.set_xalign(0.0);
            name.set_hexpand(true);
            row.append(&name);
            match info.mode(&monitor.mode) {
                Some(mode) => row.append(&chip(
                    &format!("{} · {}", mode.resolution_label(), mode.refresh_label()),
                    if mode.vrr { "chip-ok" } else { "chip-dim" },
                )),
                None => row.append(&chip(&monitor.mode, "chip-err")),
            }
            if group.is_shared() {
                let separate = gtk::Button::from_icon_name("view-restore-symbolic");
                separate.set_tooltip_text(Some("Give this monitor its own logical monitor"));
                let me = self.me_handle();
                let connector = monitor.connector.clone();
                separate.connect_clicked(move |_| {
                    if let Some(app) = me.upgrade() {
                        app.detach(&connector);
                    }
                });
                row.append(&separate);
                let handle = gtk::Image::from_icon_name("application-x-generic-symbolic");
                handle.set_tooltip_text(Some("Drag onto another monitor to mirror it"));
                handle.add_controller(drag_source(&monitor.connector));
                row.append(&handle);
            }
            content.append(&row);
        }

        let facts = format!(
            "{} · scale {} · {} · position {}, {}",
            format_size(rect.w, rect.h),
            format_scale(group.scale),
            group.transform.label(),
            rect.x,
            rect.y
        );
        let footer = gtk::Label::new(Some(&facts));
        footer.add_css_class("dim-label");
        footer.set_ellipsize(pango::EllipsizeMode::Middle);
        footer.set_xalign(0.0);
        content.append(&footer);

        let tile = adw::Bin::new();
        tile.set_child(Some(&content));
        tile.add_css_class("tile");
        tile.set_size_request(
            ((rect.w as f64 * zoom) as i32).max(170),
            ((rect.h as f64 * zoom) as i32).max(80),
        );
        tile.set_halign(gtk::Align::Start);
        tile.set_valign(gtk::Align::Start);

        tile.add_controller(self.tile_drop_target(index));
        tile.add_controller(self.tile_gesture(index, rect, &tile));
        let menu = gtk::Popover::new();
        menu.set_child(Some(&menu_list(self.tile_menu(index, labels))));
        menu.set_parent(&tile);
        let click = gtk::GestureClick::new();
        click.set_button(3);
        click.connect_pressed(move |_, _, x, y| {
            menu.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 0, 0)));
            menu.popup();
        });
        tile.add_controller(click);
        tile
    }

    fn tile_menu(&self, index: usize, labels: &[(usize, String)]) -> Vec<(String, Rc<dyn Fn()>)> {
        let item = |label: &str, handler: fn(&App, usize)| {
            let me = self.me_handle();
            (
                label.to_string(),
                Rc::new(move || {
                    if let Some(app) = me.upgrade() {
                        handler(&app, index);
                    }
                }) as Rc<dyn Fn()>,
            )
        };
        let mut items = vec![
            item("Make primary", |app, index| {
                app.edit(move |session| session.draft.set_primary(index))
            }),
            item("Switch off this monitor", App::turn_off_group),
            item("Separate every monitor", App::separate_group),
        ];
        for (other, label) in labels {
            if *other == index {
                continue;
            }
            let me = self.me_handle();
            let target = *other;
            items.push((
                format!("Mirror onto {label}"),
                Rc::new(move || {
                    if let Some(app) = me.upgrade() {
                        app.mirror_group(index, target);
                    }
                }) as Rc<dyn Fn()>,
            ));
        }
        items
    }

    fn tile_gesture(&self, index: usize, rect: Rect, tile: &adw::Bin) -> gtk::GestureDrag {
        let drag = Rc::new(RefCell::new(Drag {
            start: (rect.x, rect.y),
            proposed: (rect.x, rect.y),
        }));
        let gesture = gtk::GestureDrag::new();
        gesture.set_button(1);

        let me = self.me_handle();
        let tile2 = tile.clone();
        gesture.connect_drag_begin(move |_, _, _| {
            if let Some(app) = me.upgrade() {
                app.select_without_repaint(index, &tile2);
            }
        });

        let me = self.me_handle();
        let drag2 = drag.clone();
        let tile3 = tile.clone();
        gesture.connect_drag_update(move |_, x, y| {
            let Some(app) = me.upgrade() else { return };
            let zoom = app.zoom.get();
            let start = drag2.borrow().start;
            let proposed = (start.0 + (x / zoom) as i32, start.1 + (y / zoom) as i32);
            let (size, others) = {
                let session = app.session.borrow();
                let Some(rect) = session.draft.rect(&session.state, index) else {
                    return;
                };
                (
                    (rect.w, rect.h),
                    session
                        .draft
                        .rects(&session.state)
                        .into_iter()
                        .filter(|(i, _)| *i != index)
                        .collect::<Vec<(usize, Rect)>>(),
                )
            };
            let dominant = if x.abs() >= y.abs() {
                Axis::Horizontal
            } else {
                Axis::Vertical
            };
            let snap = geometry::pick_snap(size, &others, proposed, dominant);
            let (x, y) = match snap {
                Some(snap) => {
                    *app.guides.borrow_mut() = vec![snap.guide];
                    (snap.rect.x, snap.rect.y)
                }
                None => {
                    *app.guides.borrow_mut() = Vec::new();
                    proposed
                }
            };
            if let Some(area) = app.guide_area.borrow().as_ref() {
                area.queue_draw();
            }
            let (min_x, min_y) = app.canvas_origin.get();
            if let Some(layout) = tile3.ancestor(gtk::Fixed::static_type()) {
                if let Some(layout) = layout.downcast_ref::<gtk::Fixed>() {
                    layout.move_(
                        &tile3,
                        (x - min_x) as f64 * zoom + 16.0,
                        (y - min_y) as f64 * zoom + 16.0,
                    );
                }
            }
            drag2.borrow_mut().proposed = (x, y);
        });

        let me = self.me_handle();
        gesture.connect_drag_end(move |_, _, _| {
            let Some(app) = me.upgrade() else { return };
            let (x, y) = drag.borrow().proposed;
            *app.guides.borrow_mut() = Vec::new();
            if let Some(area) = app.guide_area.borrow().as_ref() {
                area.queue_draw();
            }
            app.edit(move |session| {
                session.draft.move_group(&session.state, index, x, y);
                session.draft.normalize(&session.state);
            });
        });
        gesture
    }

    /// Selection must not rebuild the canvas: the tile being dragged would die.
    fn select_without_repaint(&self, index: usize, tile: &adw::Bin) {
        self.session.borrow_mut().selected = Some(index);
        let _ = tile;
        self.paint_selection();
        self.rebuild_sidebar();
        self.rebuild_inspector();
    }

    fn canvas_drop_target(&self) -> gtk::DropTarget {
        let me = self.me_handle();
        drop_target(move |connector, x, y| {
            let Some(app) = me.upgrade() else {
                return false;
            };
            let zoom = app.zoom.get();
            let (min_x, min_y) = app.canvas_origin.get();
            let at = (
                ((x - 16.0) / zoom + min_x as f64) as i32,
                ((y - 16.0) / zoom + min_y as f64) as i32,
            );
            app.place_or_enable(connector, at)
        })
    }

    pub(crate) fn tile_drop_target(&self, index: usize) -> gtk::DropTarget {
        let me = self.me_handle();
        drop_target(move |connector, _, _| {
            let Some(app) = me.upgrade() else {
                return false;
            };
            app.mirror_onto(connector, index)
        })
    }

    pub fn empty_canvas(&self) -> adw::StatusPage {
        let page = adw::StatusPage::new();
        let session = self.session.borrow();
        page.set_icon_name(Some("video-display-symbolic"));
        if session.state.monitors.is_empty() {
            page.set_title("No display connected");
            page.set_description(Some("Plug a monitor in and it appears here."));
        } else {
            page.set_title("Every monitor is off");
            page.set_description(Some(
                "Turn one on in the list on the left, or drop a monitor here.",
            ));
        }
        page.set_vexpand(true);
        page
    }

    // ---- the draft operations the canvas offers --------------------------------

    pub fn detach(&self, connector: &str) {
        let connector = connector.to_string();
        let mut error = None;
        self.edit(|session| {
            let at = session
                .draft
                .group_of(&connector)
                .and_then(|index| session.draft.rect(&session.state, index))
                .map(|rect| (rect.x2() + 20, rect.y))
                .unwrap_or((0, 0));
            if let Err(e) = session.draft.detach(&session.state, &connector, at) {
                error = Some(e);
            } else {
                session.draft.normalize(&session.state);
            }
        });
        match error {
            Some(e) => self.toast(&e, true),
            None => self.toast("Monitor moved to its own logical monitor.", false),
        }
    }

    pub fn separate_group(&self, index: usize) {
        let connectors = match self.session.borrow().draft.group(index) {
            Some(group) => group.connectors(),
            None => return,
        };
        if connectors.len() < 2 {
            return;
        }
        for connector in connectors.iter().skip(1) {
            self.detach(connector);
        }
    }

    pub fn turn_off_group(&self, index: usize) {
        let connectors = match self.session.borrow().draft.group(index) {
            Some(group) => group.connectors(),
            None => return,
        };
        let mut error = None;
        self.edit(|session| {
            for connector in &connectors {
                if let Err(e) = session.draft.disable(&session.state, connector) {
                    error = Some(e);
                }
            }
        });
        if let Some(e) = error {
            self.toast(&e, true);
        }
    }

    pub fn mirror_group(&self, source: usize, target: usize) {
        let connectors = match self.session.borrow().draft.group(source) {
            Some(group) => group.connectors(),
            None => return,
        };
        let mut error = None;
        self.edit(|session| {
            for connector in &connectors {
                if let Err(e) = session.draft.merge_into(&session.state, connector, target) {
                    error = Some(e);
                }
            }
        });
        match error {
            Some(e) => self.toast(&e, true),
            None => self.toast("Monitors mirrored.", false),
        }
    }

    /// Drop on empty canvas: switch it on, or move the group it belongs to.
    fn place_or_enable(&self, connector: String, at: (i32, i32)) -> bool {
        use crate::model::state::Assignment;
        match self.session.borrow().draft.assignment(&connector) {
            Assignment::Off | Assignment::Lease => {
                let mut error = None;
                self.edit(|session| {
                    if let Err(e) = session.draft.enable(&session.state, &connector, at) {
                        error = Some(e);
                    }
                });
                match error {
                    Some(e) => {
                        self.toast(&e, true);
                        false
                    }
                    None => true,
                }
            }
            Assignment::Group(index) => {
                if self.session.borrow().draft.groups[index].monitors.len() > 1 {
                    self.detach(&connector);
                } else {
                    self.edit(move |session| {
                        session.draft.move_group(&session.state, index, at.0, at.1);
                        session.draft.normalize(&session.state);
                    });
                }
                true
            }
        }
    }

    /// Drop on a tile: join that logical monitor, from any other state.
    fn mirror_onto(&self, connector: String, target: usize) -> bool {
        if self.session.borrow().draft.group_of(&connector) == Some(target) {
            return false;
        }
        let mut error = None;
        self.edit(|session| {
            if let Err(e) = session.draft.merge_into(&session.state, &connector, target) {
                error = Some(e);
            }
        });
        match error {
            Some(e) => {
                self.toast(&e, true);
                false
            }
            None => true,
        }
    }

    pub fn arrange_visible(&self) {
        let order = self.order_for(Axis::Horizontal);
        self.edit(move |session| session.draft.auto_arrange(&session.state, &order));
    }
}

/// Menu rows as a vertical list of flat buttons.
fn menu_list(items: Vec<(String, Rc<dyn Fn()>)>) -> gtk::Box {
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 0);
    for (label, f) in items {
        let button = gtk::Button::with_label(&label);
        button.set_hexpand(true);
        button.set_halign(gtk::Align::Fill);
        button.add_css_class("flat");
        button.connect_clicked(move |_| f());
        box_.append(&button);
    }
    box_
}

fn zoom_button(icon: &str, tip: &str, direction: i32) -> gtk::Button {
    let button = gtk::Button::from_icon_name(icon);
    button.set_tooltip_text(Some(tip));
    button.set_action_name(if direction > 0 {
        Some("win.zoom-in")
    } else {
        Some("win.zoom-out")
    });
    button
}
