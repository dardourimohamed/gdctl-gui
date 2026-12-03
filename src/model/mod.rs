//! Pure model: state as the compositor reports it, the draft the user edits, the
//! geometry rules of the protocol, and the pre-flight validation that mirrors the
//! compositor's own rejections.

pub mod draft;
pub mod geometry;
pub mod state;
pub mod validate;

pub use draft::{Draft, Draft as Config, GroupDraft, Method, MonitorDraft};
pub use geometry::Rect;
pub use state::{
    Assignment, ColorMode, DisplayState, LayoutMode, ModeInfo, MonitorInfo, RgbRange, Transform,
};
