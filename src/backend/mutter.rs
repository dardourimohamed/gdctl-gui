//! The mutter backend: state over D-Bus, changes through `gdctl`.

use crate::backend::display_config::{strip_dbus_error, DisplayConfig};
use crate::backend::gdctl_cmd;
use crate::backend::{Backend, BackendError, Event, Watch};
use crate::model::draft::{Draft, Method};
use crate::model::state::DisplayState;
use std::rc::Rc;

pub struct MutterBackend {
    config: DisplayConfig,
}

impl MutterBackend {
    pub fn open() -> Result<MutterBackend, BackendError> {
        DisplayConfig::open().map(|config| MutterBackend { config })
    }
}

impl Backend for MutterBackend {
    fn name(&self) -> &'static str {
        "mutter"
    }

    fn state(&self) -> Result<DisplayState, BackendError> {
        self.config.current_state()
    }

    fn apply(
        &self,
        draft: &Draft,
        state: &DisplayState,
        method: Method,
    ) -> Result<(), BackendError> {
        let argv = draft.gdctl_argv(state, method);
        match gdctl_cmd::run(&argv) {
            Ok(_) => Ok(()),
            // A preview is a temporary configuration that reverts by itself, so a
            // failure there is the compositor's answer about the layout, not an
            // accident; unwrap the D-Bus wrapper so the reason reads cleanly.
            Err(e) if method == Method::Verify => Err(match e {
                BackendError::Rejected(reason) => BackendError::Rejected(strip_dbus_error(&reason)),
                other => other,
            }),
            Err(e) => Err(e),
        }
    }

    /// The same D-Bus method `gdctl prefs -M <connector> -b <value>` calls; the
    /// direct call keeps the brightness slider live while it is dragged.
    fn set_backlight(&self, connector: &str, value: i32) -> Result<(), BackendError> {
        self.config.set_backlight(connector, value)
    }

    fn watch(&self, on_event: Rc<dyn Fn(Event)>) -> Result<Watch, BackendError> {
        self.config.watch(on_event)
    }

    fn gdctl_path(&self) -> std::path::PathBuf {
        gdctl_cmd::gdctl_path()
    }
}
