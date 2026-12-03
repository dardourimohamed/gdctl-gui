//! Saved layouts and the settings page.

use crate::backend::Backend;
use crate::model::draft::format_scale;
use crate::model::state::LayoutMode;
use crate::profiles::{self, Fit, Profile};
use crate::ui::{app::App, chip, switch_row};
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;

impl App {
    pub fn build_profiles_page(&self) {
        let scroll = gtk::ScrolledWindow::new();
        scroll.set_child(Some(&self.profiles_box));
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        let profiles_page = self.stack.add_titled(&scroll, Some("profiles"), "Profiles");
        profiles_page.set_icon_name("bookmark-menubar-symbolic");
    }

    pub fn rebuild_profiles(&self) {
        let page = adw::PreferencesPage::new();
        let saved = adw::PreferencesGroup::builder()
            .title("Saved layouts")
            .description("Kept in ~/.config/gdctl-gui/profiles as the exact configuration, so a profile restores mirrors, scales and positions too.")
            .build();
        let list = profiles::list();
        if list.is_empty() {
            let row = adw::ActionRow::builder()
                .title("Nothing saved yet")
                .subtitle("Build a layout on the first page, then save it here.")
                .build();
            saved.add(&row);
        }
        let state = self.session.borrow().state.clone();
        for (path, profile) in &list {
            saved.add(&self.profile_row(path, profile, &state));
        }
        page.add(&saved);

        let store = adw::PreferencesGroup::builder()
            .title("Save what is on the canvas")
            .build();
        let row = adw::ActionRow::builder()
            .title("Save the layout being built")
            .subtitle("Stores the monitors, modes, mirrors, scales and positions as they are now.")
            .build();
        let save = gtk::Button::with_label("Save as…");
        save.add_css_class("suggested-action");
        let me = self.me_handle();
        save.connect_clicked(move |_| {
            let Some(app) = me.upgrade() else { return };
            let suggested = profiles::suggest_name(&app.session.borrow().state);
            let entry = adw::EntryRow::builder().title("Name").build();
            entry.set_text(&suggested);
            entry.set_activates_default(true);
            let dialog = adw::AlertDialog::builder()
                .heading("Save layout")
                .body("Give this layout a name; it is kept in your config directory.")
                .build();
            dialog.set_child(Some(&entry));
            dialog.add_response("save", "Save");
            dialog.add_response("cancel", "Cancel");
            dialog.set_response_appearance("cancel", adw::ResponseAppearance::Destructive);
            dialog.set_default_response(Some("save"));
            dialog.set_close_response("cancel");
            let me = app.me_handle();
            let window = app.window.clone();
            dialog.connect_response(None, move |_, response| {
                if response != "save" {
                    return;
                }
                let name = entry.text().to_string();
                if let Some(app) = me.upgrade() {
                    app.save_profile_as(&name);
                }
            });
            dialog.present(Some(&window));
        });
        row.add_suffix(&save);
        store.add(&row);
        page.add(&store);

        self.profiles_box.set_child(Some(&page));
    }

    fn profile_row(
        &self,
        path: &std::path::Path,
        profile: &Profile,
        state: &crate::model::state::DisplayState,
    ) -> adw::ActionRow {
        let row = adw::ActionRow::builder()
            .title(&profile.name)
            .subtitle(summary_of(profile))
            .build();
        match profiles::fit(profile, state) {
            Fit::Fits => row.add_suffix(&chip("fits this desk", "chip-ok")),
            Fit::Stale(problems) => {
                row.add_suffix(&chip(&format!("{} missing", problems.len()), "chip-warn"));
                row.set_tooltip_text(Some(&problems.join("\n")));
            }
        }
        let apply = gtk::Button::with_label("Load");
        let me = self.me_handle();
        let draft = profile.draft.clone();
        let name = profile.name.clone();
        apply.connect_clicked(move |_| {
            let draft = draft.clone();
            let name = name.clone();
            if let Some(app) = me.upgrade() {
                let problems = match profiles::fit(
                    &Profile {
                        name: name.clone(),
                        draft: draft.clone(),
                    },
                    &app.session.borrow().state,
                ) {
                    Fit::Fits => Vec::new(),
                    Fit::Stale(problems) => problems,
                };
                app.load_draft(draft, &name, &problems);
            }
        });
        row.add_suffix(&apply);

        let apply_now = gtk::Button::with_label("Load and apply");
        apply_now.add_css_class("suggested-action");
        let me = self.me_handle();
        let draft = profile.draft.clone();
        let name = profile.name.clone();
        apply_now.connect_clicked(move |_| {
            let draft = draft.clone();
            if let Some(app) = me.upgrade() {
                app.load_draft(draft, &name, &[]);
                app.apply_preferred();
            }
        });
        row.add_suffix(&apply_now);

        let del = gtk::Button::from_icon_name("user-trash-symbolic");
        del.add_css_class("flat");
        del.set_tooltip_text(Some("Delete this profile"));
        let me = self.me_handle();
        let path = path.to_path_buf();
        del.connect_clicked(move |_| {
            let path = path.clone();
            if let Some(app) = me.upgrade() {
                match profiles::delete(&path) {
                    Ok(()) => {
                        app.toast("Profile deleted.", false);
                        app.rebuild_profiles();
                    }
                    Err(e) => app.toast(&format!("Could not delete the profile: {e}"), true),
                }
            }
        });
        row.add_suffix(&del);
        row
    }

    pub fn build_preferences_page(&self) {
        let scroll = gtk::ScrolledWindow::new();
        scroll.set_child(Some(&self.preferences_box));
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        let prefs_page = self
            .stack
            .add_titled(&scroll, Some("preferences"), "Preferences");
        prefs_page.set_icon_name("preferences-system-symbolic");
    }

    pub fn rebuild_preferences(&self) {
        let page = adw::PreferencesPage::new();
        let session = self.session.borrow();
        let auto_apply = self.settings.borrow().auto_apply;

        let applying = adw::PreferencesGroup::builder().title("Applying").build();
        applying.add(&switch_row(
            "Apply changes to the compositor immediately",
            Some(
                "Off means Apply tests the configuration for a few seconds and asks whether to keep it, the way gdctl's temporary configuration does.",
            ),
            auto_apply,
            {
                let me = self.me_handle();
                move |active| {
                    let Some(app) = me.upgrade() else { return };
                    app.settings.borrow_mut().auto_apply = active;
                    let _ = profiles::save_settings(&app.settings.borrow());
                    app.toast(
                        if active {
                            "Apply now changes the screen at once."
                        } else {
                            "Apply now tests the setup and asks to keep it."
                        },
                        false,
                    );
                }
            },
        ));
        page.add(&applying);

        let layout = adw::PreferencesGroup::builder()
            .title("Layout mode")
            .description(
                "Physical layout keeps every panel at its real size and position, which is what a mixed-DPI desk wants; it accepts whole-number scales only.",
            )
            .build();
        let labels: Vec<String> = LayoutMode::ALL
            .iter()
            .map(|m| format!("{}  ·  {}", m.label(), m.hint()))
            .collect();
        let current = session.draft.layout_mode;
        let selected = LayoutMode::ALL.iter().position(|m| *m == current);
        let me = self.me_handle();
        let row = crate::ui::combo_row(
            "Mode",
            Some(if session.state.supports_layout_mode_change {
                "The compositor allows changing this."
            } else {
                "This compositor session does not allow changing the layout mode."
            }),
            &labels,
            selected,
            move |choice| {
                let Some(app) = me.upgrade() else { return };
                let Some(mode) = LayoutMode::ALL.get(choice).copied() else {
                    return;
                };
                app.edit(move |session| session.draft.set_layout_mode(&session.state, mode));
            },
        );
        row.set_sensitive(session.state.supports_layout_mode_change);
        layout.add(&row);
        if session.state.session_is_x11 {
            layout.add(&crate::ui::info_row(
                "X11 session",
                "An X11 session cannot mix scale factors, so all monitors share one.",
            ));
        }
        page.add(&layout);

        let about = adw::PreferencesGroup::builder()
            .title("This session")
            .build();
        about.add(&crate::ui::info_row(
            "Compositor",
            &format!("{} (org.gnome.Mutter.DisplayConfig)", self.backend.name()),
        ));
        about.add(&crate::ui::info_row(
            "gdctl",
            &self.backend.gdctl_path().display().to_string(),
        ));
        about.add(&crate::ui::info_row(
            "Configuration serial",
            &format!("#{}", session.state.serial),
        ));
        page.add(&about);
        drop(session);

        self.preferences_box.set_child(Some(&page));
    }
}

/// One line describing what a profile would do.
fn summary_of(profile: &Profile) -> String {
    let mut parts = vec![(match profile.draft.groups.len() {
        0 => "no monitors".to_string(),
        1 => "1 logical monitor".to_string(),
        n => format!("{n} logical monitors"),
    })
    .to_string()];
    parts.push(profile.draft.layout_mode.label().to_string());
    for group in profile.draft.groups.iter().take(4) {
        let names = group.connectors().join("+");
        parts.push(format!("{names} @{}", format_scale(group.scale)));
    }
    if profile.draft.groups.len() > 4 {
        parts.push("…".to_string());
    }
    if !profile.draft.off.is_empty() {
        parts.push(format!("{} off", profile.draft.off.len()));
    }
    parts.join(" · ")
}
