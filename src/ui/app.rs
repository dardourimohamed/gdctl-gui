//! The window: header, pages, apply pipeline, keyboard, dialogs.

use crate::backend::{Backend, BackendError, Event, MutterBackend, Watch};
use crate::model::draft::{Draft, Method};
use crate::model::{geometry, validate};
use crate::profiles::{self, Profile, Settings};
use crate::ui::{toast, Session};
use gtk::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

pub const APP_ID: &str = "io.github.dardourimohamed.GdctlGui";

const CSS: &str = r#"
.tile { background-image: none; background-color: alpha(@window_bg_color, 0.75); border: 2px solid alpha(@accent_color, 0.5); border-radius: 10px; }
.tile-selected { border-color: @accent_color; box-shadow: 0 0 0 3px alpha(@accent_color, 0.25); }
.tile-muted { opacity: 0.5; border-style: dashed; }
.chip { font-size: 0.8em; padding: 1px 8px; border-radius: 999px; background-color: alpha(@accent_color, 0.15); color: @accent_color; }
.chip-warn { background-color: alpha(@warning_color, 0.18); color: @warning_color; }
.chip-err { background-color: alpha(@error_color, 0.18); color: @error_color; }
.chip-ok { background-color: alpha(@green_4, 0.18); color: @green_4; }
.chip-dim { background-color: alpha(@window_fg_color, 0.1); color: alpha(@window_fg_color, 0.7); }
.banner { background-color: alpha(@warning_color, 0.16); border-radius: 8px; }
.banner-error { background-color: alpha(@error_color, 0.16); }
.mono { font-family: monospace; }
"#;

/// Everything the UI owns. The section files (`canvas.rs`, `sidebar.rs`,
/// `inspector.rs`, `pages.rs`) each add an `impl App` block, so no widget needs a
/// wrapper type to be reachable from more than one section.
pub struct App {
    pub window: adw::ApplicationWindow,
    pub overlay: adw::ToastOverlay,
    pub stack: gtk::Stack,
    pub title: adw::WindowTitle,
    pub apply_button: adw::SplitButton,
    pub discard_button: gtk::Button,
    pub keep_revealer: gtk::Revealer,
    pub keep_label: gtk::Label,
    pub banner_revealer: gtk::Revealer,
    pub banner_label: gtk::Label,
    pub preview_label: gtk::Label,
    pub canvas: gtk::ScrolledWindow,
    pub sidebar: adw::Bin,
    pub inspector: gtk::ScrolledWindow,
    pub profiles_box: adw::Bin,
    pub preferences_box: adw::Bin,
    pub guides: RefCell<Vec<geometry::Guide>>,
    pub guide_area: RefCell<Option<gtk::DrawingArea>>,
    /// Tile widgets of the current canvas, by group index.
    pub tiles: RefCell<Vec<(usize, adw::Bin)>>,
    /// Logical coordinate the canvas top-left corner stands for.
    pub canvas_origin: Cell<(i32, i32)>,
    /// Canvas toolbar: zoom, layout mode, arrange.
    pub canvas_bar: gtk::Box,
    pub zoom_label: gtk::Label,
    pub layout_mode_row: RefCell<Option<gtk::DropDown>>,
    pub zoom: Cell<f64>,
    pub session: RefCell<Session>,
    pub settings: RefCell<Settings>,
    pub backend: Rc<MutterBackend>,
    pub watch: RefCell<Option<Watch>>,
    pub keep_timer: RefCell<Option<glib::SourceId>>,
    pub revert_to: RefCell<Option<Draft>>,
    pub actions: gio::SimpleActionGroup,
    /// Handle for closures that outlive the borrow they were created in.
    pub me: RefCell<Weak<App>>,
}

pub fn run(settings: Settings, backend: MutterBackend, shot: Option<String>) -> i32 {
    load_css();
    // A capture runs beside any window already open rather than waking it, so it
    // does not have to share the bus name.
    let flags = if shot.is_some() {
        gio::ApplicationFlags::NON_UNIQUE
    } else {
        gio::ApplicationFlags::empty()
    };
    let application = adw::Application::new(Some(APP_ID), flags);
    let backend = Rc::new(backend);
    let settings = Rc::new(RefCell::new(settings));
    application.connect_activate(move |application| {
        let state = match backend.state() {
            Ok(state) => state,
            Err(e) => {
                show_startup_error(application, &e.to_string());
                return;
            }
        };
        let app = App::build(application, backend.clone(), state, settings.clone());
        // Every handler holds a weak handle to the app, so the window has to keep
        // it alive: the run loop returns when the window closes, and with it the
        // process.
        let window = app.window.clone();
        std::mem::forget(app);
        let Some(path) = shot.clone() else { return };
        let application = application.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(700), move || {
            match write_png(&window, &path) {
                Ok(()) => println!("Wrote {path}"),
                Err(e) => eprintln!("gdctl-gui: {e}"),
            }
            application.quit();
        });
    });
    // The command line is ours: hand GTK the arguments it knows about, which is
    // everything except the ones this program has already consumed.
    let mut gtk_args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(at) = gtk_args.iter().position(|arg| arg == "--screenshot") {
        gtk_args.drain(at..gtk_args.len().min(at + 2));
    }
    application.run_with_args(&gtk_args);
    0
}

/// How long a temporary configuration stays under offer before the app assumes
/// the user walked away and stops asking whether to keep it.
const KEEP_SECONDS: u32 = 15;

fn load_css() {
    let Some(display) = gdk::Display::default() else {
        return;
    };
    let provider = gtk::CssProvider::new();
    provider.load_from_string(CSS);
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

/// One frame of the window straight to a file. The documentation picture is the
/// window rather than the desktop, and not every compositor offers a screen
/// capture protocol a helper tool could use.
#[allow(deprecated)]
fn write_png(window: &adw::ApplicationWindow, path: &str) -> Result<(), String> {
    let snapshot = gtk::Snapshot::new();
    let child = gtk::prelude::WidgetExt::first_child(window).ok_or("the window has no content")?;
    gtk::prelude::WidgetExt::snapshot_child(window, &child, &snapshot);
    let node = snapshot.to_node().ok_or("nothing was drawn")?;
    // The window paints its own background, and a snapshot of its contents
    // starts below that, so the frame is laid over the background the window
    // would have shown: a screenshot with holes in it is not a screenshot.
    let frame = gtk::Snapshot::new();
    frame.render_background(
        &window.style_context(),
        0.0,
        0.0,
        f64::from(window.width()),
        f64::from(window.height()),
    );
    frame.append_node(&node);
    let node = frame.to_node().ok_or("nothing was drawn")?;
    let surface = window.surface().ok_or("the window is not mapped")?;
    let Some(renderer) = gtk::gsk::Renderer::for_surface(&surface) else {
        return Err("no renderer for this window".to_string());
    };
    // No bounds: the renderer uses the node's own, which is the whole window.
    renderer
        .render_texture(&node, None)
        .save_to_png(path)
        .map_err(|e| e.to_string())
}

fn show_startup_error(application: &adw::Application, message: &str) {
    let window = adw::ApplicationWindow::new(application);
    let page = adw::StatusPage::new();
    page.set_icon_name(Some("dialog-error-symbolic"));
    page.set_title("gdctl-gui cannot start");
    page.set_description(Some(message));
    window.set_content(Some(&page));
    window.set_default_size(560, 260);
    window.present();
}

impl App {
    fn build(
        application: &adw::Application,
        backend: Rc<MutterBackend>,
        state: crate::model::state::DisplayState,
        settings: Rc<RefCell<Settings>>,
    ) -> Rc<App> {
        let window = adw::ApplicationWindow::new(application);
        window.set_title(Some("gdctl-gui"));
        let (width, height) = settings
            .borrow()
            .window
            .filter(|(w, h)| *w > 200 && *h > 200)
            .unwrap_or((1180, 740));
        window.set_default_size(width, height);

        let app = Rc::new(App {
            overlay: adw::ToastOverlay::new(),
            stack: gtk::Stack::builder().vhomogeneous(false).build(),
            window,
            title: adw::WindowTitle::new("gdctl-gui", ""),
            apply_button: adw::SplitButton::builder()
                .label("Apply")
                .action_name("win.apply")
                .build(),
            discard_button: gtk::Button::with_label("Discard"),
            keep_revealer: gtk::Revealer::new(),
            keep_label: gtk::Label::new(None),
            banner_revealer: gtk::Revealer::new(),
            banner_label: gtk::Label::new(None),
            preview_label: gtk::Label::new(None),
            canvas: gtk::ScrolledWindow::new(),
            sidebar: adw::Bin::new(),
            inspector: gtk::ScrolledWindow::new(),
            profiles_box: adw::Bin::new(),
            preferences_box: adw::Bin::new(),
            guides: RefCell::new(Vec::new()),
            tiles: RefCell::new(Vec::new()),
            canvas_origin: Cell::new((0, 0)),
            canvas_bar: gtk::Box::new(gtk::Orientation::Horizontal, 6),
            zoom_label: gtk::Label::new(Some("30 %")),
            layout_mode_row: RefCell::new(None),
            guide_area: RefCell::new(None),
            zoom: Cell::new(0.3),
            session: RefCell::new(Session::new(state)),
            settings: RefCell::new(std::mem::take(&mut settings.borrow_mut())),
            backend,
            watch: RefCell::new(None),
            keep_timer: RefCell::new(None),
            revert_to: RefCell::new(None),
            actions: gio::SimpleActionGroup::new(),
            me: RefCell::new(Weak::new()),
        });
        *app.me.borrow_mut() = Rc::downgrade(&app);

        app.build_canvas_bar();
        app.build_layout_page();
        app.build_profiles_page();
        app.build_preferences_page();
        app.build_chrome();
        app.window.insert_action_group("win", Some(&app.actions));
        app.connect_actions();

        // The first zoom is the one the layout should get, and the canvas only
        // knows its size once the window has been laid out, which the idle runs
        // after.
        {
            let me = app.me_handle();
            glib::idle_add_local_once(move || {
                if let Some(app) = me.upgrade() {
                    app.fit_zoom();
                }
            });
        }
        set_accels(application);

        let weak = Rc::downgrade(&app);
        app.window.connect_close_request(move |window| {
            if let Some(app) = weak.upgrade() {
                let (width, height) = window.default_size();
                let mut settings = app.settings.borrow_mut();
                settings.window = Some((width, height));
                let _ = profiles::save_settings(&settings);
            }
            glib::Propagation::Proceed
        });

        app.refresh();
        app.window.present();
        app.start_watch();
        app
    }

    /// Header, validation banner, keep-or-revert bar, footer preview.
    fn build_chrome(&self) {
        let menu = gio::Menu::new();
        for (label, action) in [
            ("Undo", "win.undo"),
            ("Redo", "win.redo"),
            ("Reload from the compositor", "win.reload"),
        ] {
            menu.append(Some(label), Some(action));
        }
        menu.append_section(
            None,
            &section(&[
                ("Arrange left to right", "win.arrange"),
                ("Arrange top to bottom", "win.arrange-vertical"),
                ("Zoom in", "win.zoom-in"),
                ("Zoom out", "win.zoom-out"),
                ("Actual size", "win.zoom-reset"),
                ("Fit to window", "win.zoom-fit"),
            ]),
        );
        menu.append_section(
            None,
            &section(&[
                ("Verify with gdctl", "win.verify"),
                ("Apply persistently", "win.apply-persistent"),
                ("Test, then revert", "win.apply-temporary"),
            ]),
        );
        menu.append_section(
            None,
            &section(&[
                ("Profiles", "win.profiles"),
                ("Keyboard shortcuts", "win.shortcuts"),
                ("About gdctl-gui", "win.about"),
            ]),
        );
        let menu_button = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .tooltip_text("Main menu")
            .build();
        menu_button.set_menu_model(Some(&menu));

        let switcher = gtk::StackSwitcher::builder().stack(&self.stack).build();

        let header = adw::HeaderBar::new();
        header.pack_start(&menu_button);
        header.pack_start(&switcher);
        header.set_title_widget(Some(&self.title));
        self.discard_button.set_tooltip_text(Some(
            "Forget the changes and show what the compositor is running",
        ));
        header.pack_end(&self.apply_button);
        header.pack_end(&self.discard_button);
        let secondary = gio::Menu::new();
        secondary.append(Some("Apply and keep"), Some("win.apply-persistent"));
        secondary.append(
            Some("Test for a few seconds, then revert"),
            Some("win.apply-temporary"),
        );
        secondary.append(Some("Verify without applying"), Some("win.verify"));
        self.apply_button.set_menu_model(Some(&secondary));
        self.apply_button
            .set_tooltip_text(Some("Hand this configuration to the compositor"));

        let banner_box = bar("banner");
        self.banner_label.set_xalign(0.0);
        self.banner_label.set_wrap(true);
        self.banner_label.set_hexpand(true);
        banner_box.append(&self.banner_label);
        banner_box.append(&action_button("Details", {
            let me = self.me.borrow().clone();
            move || {
                if let Some(app) = me.upgrade() {
                    app.show_issues();
                }
            }
        }));
        banner_box.append(&action_button("Fix layout", {
            let me = self.me.borrow().clone();
            move || {
                if let Some(app) = me.upgrade() {
                    app.arrange(geometry::Axis::Horizontal);
                }
            }
        }));
        self.banner_revealer.set_child(Some(&banner_box));
        self.banner_revealer.set_reveal_child(false);

        let keep_box = bar("banner");
        self.keep_label.set_xalign(0.0);
        self.keep_label.set_wrap(true);
        self.keep_label.set_hexpand(true);
        keep_box.append(&self.keep_label);
        let keep = action_button("Keep", {
            let me = self.me.borrow().clone();
            move || {
                if let Some(app) = me.upgrade() {
                    app.apply_now(Method::Persistent);
                    app.stop_keep_countdown();
                    app.toast("Kept.", false);
                }
            }
        });
        keep.add_css_class("suggested-action");
        keep_box.append(&keep);
        keep_box.append(&action_button("Revert now", {
            let me = self.me.borrow().clone();
            move || {
                if let Some(app) = me.upgrade() {
                    app.revert_now();
                }
            }
        }));
        self.keep_revealer.set_child(Some(&keep_box));
        self.keep_revealer.set_reveal_child(false);

        let footer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        footer.set_margin_start(12);
        footer.set_margin_end(12);
        footer.set_margin_top(6);
        footer.set_margin_bottom(6);
        self.preview_label.add_css_class("mono");
        self.preview_label.add_css_class("dim-label");
        self.preview_label
            .set_ellipsize(pango::EllipsizeMode::Middle);
        self.preview_label.set_selectable(true);
        self.preview_label.set_hexpand(true);
        self.preview_label.set_xalign(0.0);
        self.preview_label
            .set_tooltip_text(Some("The gdctl command this configuration applies"));
        footer.append(&self.preview_label);

        let top = gtk::Box::new(gtk::Orientation::Vertical, 0);
        top.append(&header);
        top.append(&self.banner_revealer);
        top.append(&self.keep_revealer);
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.append(&top);
        self.overlay.set_child(Some(&self.stack));
        self.stack.set_vexpand(true);
        content.append(&self.overlay);
        content.append(&footer);
        self.window.set_content(Some(&content));
    }

    fn connect_actions(&self) {
        self.add_action("undo", |app| {
            app.session.borrow_mut().undo();
            app.refresh();
        });
        self.add_action("redo", |app| {
            app.session.borrow_mut().redo();
            app.refresh();
        });
        self.add_action("reload", |app| app.reload_from_compositor(false));
        self.add_action("arrange", |app| app.arrange(geometry::Axis::Horizontal));
        self.add_action("arrange-vertical", |app| {
            app.arrange(geometry::Axis::Vertical)
        });
        self.add_action("apply", |app| {
            let method = if app.settings.borrow().auto_apply {
                Method::Persistent
            } else {
                Method::Temporary
            };
            app.apply_now(method);
        });
        self.add_action("apply-persistent", |app| app.apply_now(Method::Persistent));
        self.add_action("apply-temporary", |app| {
            app.apply_now(Method::Temporary);
        });
        self.add_action("verify", |app| app.apply_now(Method::Verify));
        self.add_action("zoom-in", |app| app.set_zoom(app.zoom.get() * 1.3));
        self.add_action("zoom-out", |app| app.set_zoom(app.zoom.get() / 1.3));
        self.add_action("zoom-reset", |app| app.set_zoom(1.0));
        self.add_action("zoom-fit", |app| app.fit_zoom());
        self.add_action("profiles", |app| {
            app.stack.set_visible_child_name("profiles")
        });
        self.add_action("close-window", |app| app.window.close());
        self.add_action("quit", |app| app.window.close());
        self.add_action("about", |app| app.show_about());
        self.add_action("shortcuts", |app| app.show_shortcuts());

        self.discard_button.connect_clicked({
            let me = self.me.borrow().clone();
            move |_| {
                if let Some(app) = me.upgrade() {
                    app.session.borrow_mut().reset();
                    app.refresh();
                    app.toast("Changes discarded.", false);
                }
            }
        });
    }

    fn add_action(&self, name: &str, handler: fn(&Rc<App>)) {
        let action = gio::SimpleAction::new(name, None);
        let weak = self.me.borrow().clone();
        action.connect_activate(move |_, _| {
            if let Some(app) = weak.upgrade() {
                handler(&app);
            }
        });
        self.actions.add_action(&action);
    }

    fn set_zoom(&self, zoom: f64) {
        self.zoom.set(zoom.clamp(0.06, 2.0));
        self.rebuild_canvas();
    }

    /// Zoom that makes the whole layout fit the canvas.
    pub fn fit_zoom(&self) {
        let (_left, _top, width, height) = {
            let session = self.session.borrow();
            let rects: Vec<_> = session
                .draft
                .rects(&session.state)
                .into_iter()
                .map(|(_, rect)| rect)
                .collect();
            geometry::bounding_box(&rects)
        };
        let avail_w = f64::from(self.canvas.width()) - 48.0;
        let avail_h = f64::from(self.canvas.height()) - 48.0;
        if width <= 0 || height <= 0 || avail_w < 80.0 || avail_h < 80.0 {
            return;
        }
        self.set_zoom((avail_w / f64::from(width)).min(avail_h / f64::from(height)));
    }

    /// Run `f` on the session, then redraw every section.
    pub fn edit(&self, f: impl FnOnce(&mut Session)) {
        {
            let mut session = self.session.borrow_mut();
            f(&mut session);
            session.commit();
        }
        self.refresh();
    }

    pub fn toast(&self, text: &str, error: bool) {
        toast(&self.overlay, text, error);
    }

    pub fn select(&self, index: usize) {
        self.session.borrow_mut().selected = Some(index);
        self.rebuild_canvas();
        self.rebuild_inspector();
        self.rebuild_sidebar();
    }

    pub fn select_monitor(&self, connector: &str) {
        let index = self.session.borrow().draft.group_of(connector);
        if index.is_some() {
            self.session.borrow_mut().selected = index;
            self.refresh();
        }
    }

    /// A handle closures may hold without keeping the window alive.
    pub fn me_handle(&self) -> Weak<App> {
        self.me.borrow().clone()
    }

    /// The group the user is pointed at, if any.
    pub fn selection(&self) -> Option<usize> {
        self.session.borrow().selected
    }

    /// Switch a monitor back on, placed to the right of everything else.
    pub fn turn_on(&self, connector: &str) {
        let connector = connector.to_string();
        let mut error = None;
        self.edit(|session| {
            let rects = session.draft.rects(&session.state);
            let at = if rects.is_empty() {
                (0, 0)
            } else {
                let right = rects.iter().map(|(_, rect)| rect.x2()).max().unwrap_or(0);
                (right + 20, 0)
            };
            if let Err(e) = session.draft.enable(&session.state, &connector, at) {
                error = Some(e);
            }
        });
        if let Some(e) = error {
            self.toast(&e, true);
        }
    }

    pub fn nudge(&self, dx: i32, dy: i32) {
        let Some(index) = self.selection() else {
            return;
        };
        self.edit(move |session| {
            let Some(rect) = session.draft.rect(&session.state, index) else {
                return;
            };
            session
                .draft
                .move_group(&session.state, index, rect.x + dx, rect.y + dy);
            session.draft.normalize(&session.state);
        });
    }

    fn arrange(&self, axis: geometry::Axis) {
        let order = self.order_for(axis);
        self.edit(move |session| session.draft.auto_arrange(&session.state, &order));
        self.toast(
            "Logical monitors re-placed with no gaps and no overlaps.",
            false,
        );
    }

    /// Current visual order, so arranging keeps the shape the user made.
    pub(crate) fn order_for(&self, axis: geometry::Axis) -> Vec<usize> {
        let session = self.session.borrow();
        let mut entries: Vec<(usize, i32, i32)> = session
            .draft
            .rects(&session.state)
            .into_iter()
            .map(|(i, rect)| (i, rect.x, rect.y))
            .collect();
        if axis == geometry::Axis::Vertical {
            entries.sort_by(|a, b| a.2.cmp(&b.2).then(a.1.cmp(&b.1)));
        } else {
            entries.sort_by(|a, b| a.1.cmp(&b.1).then(a.2.cmp(&b.2)));
        }
        entries.into_iter().map(|(i, _, _)| i).collect()
    }

    pub fn reload_from_compositor(&self, quiet: bool) {
        match self.backend.state() {
            Err(e) => self.toast(&e.to_string(), true),
            Ok(state) => {
                let dirty = {
                    let mut session = self.session.borrow_mut();
                    let dirty = session.draft.changed(&session.state);
                    session.state = state;
                    session.draft = Draft::from_state(&session.state);
                    session.selected = session.draft.groups.iter().position(|g| g.primary);
                    session.history.clear();
                    session.history_index = 0;
                    session.commit();
                    dirty && !quiet
                };
                self.refresh();
                if dirty {
                    self.toast(
                        "The compositor moved on; your unapplied edits were dropped.",
                        true,
                    );
                }
            }
        }
    }

    fn start_watch(&self) {
        let me = self.me_handle();
        let on_event = Rc::new(move |event| {
            let Some(app) = me.upgrade() else { return };
            match event {
                Event::Changed => {
                    if !app.keep_revealer.reveals_child() {
                        app.reload_from_compositor(true);
                    }
                }
            }
        });
        match self.backend.watch(on_event) {
            Err(e) => self.toast(&e.to_string(), true),
            Ok(watch) => *self.watch.borrow_mut() = Some(watch),
        }
    }

    /// Apply the way the settings say: at once, or as a test.
    pub fn apply_preferred(&self) {
        let method = if self.settings.borrow().auto_apply {
            Method::Persistent
        } else {
            Method::Temporary
        };
        self.apply_now(method);
    }

    /// Validate, then hand the draft to the compositor.
    fn apply_now(&self, method: Method) {
        let (draft, state) = {
            let session = self.session.borrow();
            let issues = validate::validate(&session.draft, &session.state);
            if !issues.is_empty() {
                drop(session);
                self.refresh();
                self.toast(
                    &format!("Cannot apply: {}", validate::headline(&issues)),
                    true,
                );
                return;
            }
            (session.draft.clone(), session.state.clone())
        };
        match self.backend.apply(&draft, &state, method) {
            Err(e) => self.toast(&describe(&e), true),
            Ok(()) => match method {
                Method::Verify => self.toast("The compositor accepts this configuration.", false),
                Method::Persistent => {
                    self.stop_keep_countdown();
                    self.reload_from_compositor(true);
                    self.toast("Applied.", false);
                }
                Method::Temporary => {
                    *self.revert_to.borrow_mut() = Some(Draft::from_state(&state));
                    self.reload_from_compositor(true);
                    self.start_keep_countdown();
                }
            },
        }
    }

    fn start_keep_countdown(&self) {
        self.stop_keep_countdown();
        self.keep_revealer.set_reveal_child(true);
        let left = Rc::new(Cell::new(KEEP_SECONDS));
        let label = self.keep_label.clone();
        let revealer = self.keep_revealer.clone();
        let weak = self.me.borrow().clone();
        let timer = glib::timeout_add_local(std::time::Duration::from_secs(1), {
            let left = left.clone();
            move || {
                left.set(left.get().saturating_sub(1));
                label.set_label(&keep_text(left.get()));
                if left.get() == 0 {
                    revealer.set_reveal_child(false);
                    if let Some(app) = weak.upgrade() {
                        app.keep_timer.borrow_mut().take();
                        app.reload_from_compositor(true);
                        app.toast(
                            "Not confirmed: the compositor put the old setup back.",
                            true,
                        );
                    }
                    glib::ControlFlow::Break
                } else {
                    glib::ControlFlow::Continue
                }
            }
        });
        *self.keep_timer.borrow_mut() = Some(timer);
        self.keep_label.set_label(&keep_text(KEEP_SECONDS));
    }

    fn stop_keep_countdown(&self) {
        if let Some(timer) = self.keep_timer.borrow_mut().take() {
            timer.remove();
        }
        self.keep_revealer.set_reveal_child(false);
    }

    fn revert_now(&self) {
        self.stop_keep_countdown();
        let Some(draft) = self.revert_to.borrow().clone() else {
            self.reload_from_compositor(true);
            return;
        };
        let state = self.session.borrow().state.clone();
        match self.backend.apply(&draft, &state, Method::Persistent) {
            Ok(()) => {
                *self.revert_to.borrow_mut() = None;
                self.reload_from_compositor(true);
                self.toast("Reverted.", false);
            }
            Err(e) => self.toast(&describe(&e), true),
        }
    }

    fn show_issues(&self) {
        let issues = self.session.borrow().issues.clone();
        let body: String = issues
            .iter()
            .map(|issue| format!("•  {}", issue.message))
            .collect::<Vec<_>>()
            .join("\n");
        let dialog = adw::MessageDialog::new(
            Some(&self.window.clone().upcast::<gtk::Window>()),
            Some("What stops this from being applied"),
            Some(&body),
        );
        dialog.add_response("close", "_Close");
        dialog.set_default_response(Some("close"));
        dialog.present();
    }

    fn show_about(&self) {
        adw::AboutWindow::builder()
            .transient_for(&self.window)
            .application_name("gdctl-gui")
            .application_icon("preferences-desktop-display-symbolic")
            .developer_name("Mohamed Dardour")
            .version(env!("CARGO_PKG_VERSION"))
            .license_type(gtk::License::Gpl30)
            .website("https://github.com/dardourimohamed/gdctl-gui")
            .issue_url("https://github.com/dardourimohamed/gdctl-gui/issues")
            .comments("A display manager for the GNOME compositor: layouts, clone groups, fractional scaling, refresh rates and leasing.")
            .build()
            .present();
    }

    fn show_shortcuts(&self) {
        let builder = gtk::Builder::from_string(SHORTCUTS);
        let window = builder
            .object::<gtk::ShortcutsWindow>("shortcuts")
            .expect("shortcuts ui");
        window.set_transient_for(Some(&self.window.clone().upcast::<gtk::Window>()));
        window.present();
    }

    /// Redraw every section from the session. Cheap: a handful of widgets.
    pub fn refresh(&self) {
        let issues = {
            let session = self.session.borrow();
            validate::validate(&session.draft, &session.state)
        };
        self.session.borrow_mut().issues = issues.clone();

        {
            let session = self.session.borrow();
            let groups = session.draft.groups.len();
            let used = session.draft.monitors().len();
            let mut subtitle = format!(
                "{groups} logical {} · {} {} in use",
                if groups == 1 { "monitor" } else { "monitors" },
                used,
                if used == 1 { "monitor" } else { "monitors" }
            );
            if !session.draft.off.is_empty() {
                subtitle += &format!(" · {} off", session.draft.off.len());
            }
            if !session.draft.leased.is_empty() {
                subtitle += &format!(" · {} leased", session.draft.leased.len());
            }
            if session.draft.changed(&session.state) {
                subtitle += " · not applied";
            }
            self.title.set_subtitle(&subtitle);
            self.preview_label.set_label(&session.draft.command_line(
                &session.state,
                if session.state.session_is_x11 || self.settings.borrow().auto_apply {
                    Method::Persistent
                } else {
                    Method::Temporary
                },
            ));
        }

        let headline = validate::headline(&issues);
        self.banner_label.set_label(&headline);
        self.banner_revealer.set_reveal_child(!headline.is_empty());
        if let Some(box_) = self.banner_revealer.child() {
            box_.remove_css_class("banner-error");
            if issues.iter().any(|issue| {
                matches!(
                    issue.code,
                    validate::Code::Overlap
                        | validate::Code::NotAdjacent
                        | validate::Code::Offset
                        | validate::Code::MissingPrimary
                        | validate::Code::MultiplePrimary
                        | validate::Code::Empty
                )
            }) {
                box_.add_css_class("banner-error");
            }
        }

        self.rebuild_canvas();
        self.rebuild_sidebar();
        self.rebuild_inspector();
        self.rebuild_profiles();
        self.rebuild_preferences();

        let session = self.session.borrow();
        self.apply_button.set_sensitive(
            session.draft.changed(&session.state)
                && session.state.apply_allowed
                && issues.is_empty(),
        );
        self.discard_button
            .set_sensitive(session.draft.changed(&session.state));
        for (name, enabled) in [("undo", session.can_undo()), ("redo", session.can_redo())] {
            if let Some(action) = self
                .actions
                .lookup_action(name)
                .and_then(|action| action.downcast::<gio::SimpleAction>().ok())
            {
                action.set_enabled(enabled);
            }
        }
    }

    /// A profile replaces the draft wholesale.
    pub fn load_draft(&self, draft: Draft, name: &str, problems: &[String]) {
        self.stack.set_visible_child_name("layout");
        self.edit(move |session| {
            session.draft = draft;
            session.selected = session.draft.groups.iter().position(|g| g.primary);
        });
        if problems.is_empty() {
            self.toast(&format!("Loaded “{name}”. Apply to make it real."), false);
        } else {
            self.toast(
                &format!("Loaded “{name}”, but {}", problems.join("; ")),
                true,
            );
        }
    }

    pub fn save_profile_as(&self, name: &str) {
        let draft = self.session.borrow().draft.clone();
        let profile = Profile {
            name: name.to_string(),
            draft,
        };
        match profiles::save(&profile) {
            Ok(path) => {
                self.toast(&format!("Saved “{name}” ({}).", path.display()), false);
                self.rebuild_profiles();
            }
            Err(e) => self.toast(&format!("Could not save the profile: {e}"), true),
        }
    }
}

fn section(items: &[(&str, &str)]) -> gio::Menu {
    let menu = gio::Menu::new();
    for (label, action) in items {
        menu.append(Some(label), Some(action));
    }
    menu
}

fn bar(css: &str) -> gtk::Box {
    let box_ = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    box_.set_margin_start(12);
    box_.set_margin_end(12);
    box_.set_margin_top(6);
    box_.set_margin_bottom(6);
    box_.add_css_class(css);
    box_
}

fn action_button<F: Fn() + 'static>(label: &str, f: F) -> gtk::Button {
    let button = gtk::Button::with_label(label);
    button.connect_clicked(move |_| f());
    button
}

fn keep_text(left: u32) -> String {
    format!("Testing this setup. The compositor puts the old one back unless you confirm — {left} s left.")
}

fn describe(error: &BackendError) -> String {
    match error {
        BackendError::Rejected(reason) => {
            format!("The compositor rejected this configuration: {reason}")
        }
        other => other.to_string(),
    }
}

fn set_accels(application: &adw::Application) {
    for (action, accels) in [
        ("win.apply", &["<primary>Return"] as &[&str]),
        ("win.undo", &["<primary>z"]),
        ("win.redo", &["<primary><shift>z", "<primary>y"]),
        ("win.reload", &["<primary>r"]),
        ("win.arrange", &["<primary>f"]),
        ("win.arrange-vertical", &["<primary><shift>f"]),
        ("win.verify", &["<primary><shift>v"]),
        ("win.profiles", &["<primary>p"]),
        ("win.zoom-in", &["<primary>plus", "<primary>equal"]),
        ("win.zoom-out", &["<primary>minus"]),
        ("win.zoom-reset", &["<primary>0"]),
        ("win.zoom-fit", &["<primary>9"]),
        ("win.shortcuts", &["F1"]),
        ("win.close-window", &["<primary>w"]),
        ("win.quit", &["<primary>q"]),
    ] {
        application.set_accels_for_action(action, accels);
    }
}

const SHORTCUTS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<interface>
  <object class="GtkShortcutsWindow" id="shortcuts">
    <property name="modal">true</property>
    <child>
      <object class="GtkShortcutsSection">
        <property name="section-name">layout</property>
        <property name="visible">true</property>
        <child>
          <object class="GtkShortcutsGroup">
            <property name="title">Layout</property>
            <property name="visible">true</property>
            <child><object class="GtkShortcutsShortcut"><property name="title">Apply</property><property name="accelerator">&lt;primary&gt;Return</property><property name="visible">true</property></object></child>
            <child><object class="GtkShortcutsShortcut"><property name="title">Verify without applying</property><property name="accelerator">&lt;primary&gt;&lt;shift&gt;V</property><property name="visible">true</property></object></child>
            <child><object class="GtkShortcutsShortcut"><property name="title">Undo</property><property name="accelerator">&lt;primary&gt;Z</property><property name="visible">true</property></object></child>
            <child><object class="GtkShortcutsShortcut"><property name="title">Redo</property><property name="accelerator">&lt;primary&gt;&lt;shift&gt;Z</property><property name="visible">true</property></object></child>
            <child><object class="GtkShortcutsShortcut"><property name="title">Arrange left to right</property><property name="accelerator">&lt;primary&gt;F</property><property name="visible">true</property></object></child>
            <child><object class="GtkShortcutsShortcut"><property name="title">Arrange top to bottom</property><property name="accelerator">&lt;primary&gt;&lt;shift&gt;F</property><property name="visible">true</property></object></child>
            <child><object class="GtkShortcutsShortcut"><property name="title">Reload from the compositor</property><property name="accelerator">&lt;primary&gt;R</property><property name="visible">true</property></object></child>
            <child><object class="GtkShortcutsShortcut"><property name="title">Saved layouts</property><property name="accelerator">&lt;primary&gt;P</property><property name="visible">true</property></object></child>
            <child><object class="GtkShortcutsShortcut"><property name="title">Zoom in</property><property name="accelerator">&lt;primary&gt;plus</property><property name="visible">true</property></object></child>
            <child><object class="GtkShortcutsShortcut"><property name="title">Zoom out</property><property name="accelerator">&lt;primary&gt;minus</property><property name="visible">true</property></object></child>
            <child><object class="GtkShortcutsShortcut"><property name="title">Actual size</property><property name="accelerator">&lt;primary&gt;0</property><property name="visible">true</property></object></child>
            <child><object class="GtkShortcutsShortcut"><property name="title">Fit to window</property><property name="accelerator">&lt;primary&gt;9</property><property name="visible">true</property></object></child>
            <child><object class="GtkShortcutsShortcut"><property name="title">Keyboard shortcuts</property><property name="accelerator">F1</property><property name="visible">true</property></object></child>
          </object>
        </child>
        <child>
          <object class="GtkShortcutsGroup">
            <property name="title">Selected logical monitor</property>
            <property name="visible">true</property>
            <child><object class="GtkShortcutsShortcut"><property name="title">Nudge by one pixel</property><property name="accelerator">Left</property><property name="visible">true</property></object></child>
            <child><object class="GtkShortcutsShortcut"><property name="title">Nudge by ten pixels</property><property name="accelerator">&lt;shift&gt;Right</property><property name="visible">true</property></object></child>
          </object>
        </child>
      </object>
    </child>
  </object>
</interface>
"#;
