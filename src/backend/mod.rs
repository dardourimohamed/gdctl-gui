//! Backends: where the display state comes from and where a new configuration
//! goes. One implementation exists today (mutter + `gdctl`); the trait is the
//! seam another desktop would plug into.

pub mod display_config;
pub mod gdctl_cmd;
pub mod mutter;

use crate::model::draft::{Draft, Method};
use crate::model::state::DisplayState;
use std::rc::Rc;

pub use mutter::MutterBackend;

#[derive(Debug, thiserror::Error)]
pub enum BackendError {
    /// No session bus, or a compositor that does not implement the interface.
    #[error("{0}")]
    Unavailable(String),
    /// `gdctl` could not be run.
    #[error("{0}")]
    NoGdctl(String),
    /// The compositor or `gdctl` refused the configuration; the string is the
    /// reason to show the user.
    #[error("{0}")]
    Rejected(String),
    /// D-Bus or I/O failure.
    #[error("{0}")]
    Failed(String),
}

/// Everything a backend must provide. Reads are structured (D-Bus); writes go
/// through `gdctl`, so the command line the UI previews is the command that runs.
pub trait Backend {
    fn name(&self) -> &'static str;

    /// The configuration the compositor is running right now.
    fn state(&self) -> Result<DisplayState, BackendError>;

    /// Hand `draft` to the compositor.
    fn apply(
        &self,
        draft: &Draft,
        state: &DisplayState,
        method: Method,
    ) -> Result<(), BackendError>;

    /// Change a monitor's backlight, which is what `gdctl prefs -M <c> -b <v>` does.
    fn set_backlight(&self, connector: &str, value: i32) -> Result<(), BackendError>;

    /// Report monitors appearing, disappearing or being reconfigured elsewhere.
    /// `on_event` runs on the main context.
    fn watch(&self, on_event: Rc<dyn Fn(Event)>) -> Result<Watch, BackendError>;

    /// The `gdctl` binary in use, for the about screen.
    fn gdctl_path(&self) -> std::path::PathBuf;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Monitors appeared, disappeared or the configuration changed elsewhere.
    Changed,
}

/// A live subscription to compositor changes; stops when dropped.
pub struct Watch {
    poller: Option<glib::SourceId>,
}

impl Watch {
    pub fn new(poller: glib::SourceId) -> Watch {
        Watch {
            poller: Some(poller),
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(id) = self.poller.take() {
            id.remove();
        }
    }
}
