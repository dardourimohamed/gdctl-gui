//! Reading the compositor's display state over D-Bus.
//!
//! The reply of `GetCurrentState` is a nested variant:
//!
//! ```text
//! (u serial,
//!  a((ssss) a(siiddada{sv}) a{sv})   monitors
//!  a(iiduba(ssss) a{sv})             logical monitors
//!  a{sv})                            properties
//! ```
//!
//! It is walked by index rather than deserialised into one tuple type, so an
//! unexpected or missing property degrades a field instead of failing the read.

use crate::backend::{BackendError, Event, Watch};
use crate::model::state::{
    BacklightInfo, ColorMode, DisplayState, LayoutMode, LogicalMonitorState, ModeInfo, MonitorInfo,
    RgbRange, Transform,
};
use gio::prelude::*;
use glib::Variant;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

pub const BUS_NAME: &str = "org.gnome.Mutter.DisplayConfig";
pub const OBJECT_PATH: &str = "/org/gnome/Mutter/DisplayConfig";
pub const INTERFACE: &str = "org.gnome.Mutter.DisplayConfig";

pub struct DisplayConfig {
    proxy: gio::DBusProxy,
}

impl DisplayConfig {
    /// Connect to the compositor on the session bus.
    pub fn open() -> Result<DisplayConfig, BackendError> {
        let proxy = gio::DBusProxy::for_bus_sync(
            gio::BusType::Session,
            gio::DBusProxyFlags::NONE,
            None,
            BUS_NAME,
            OBJECT_PATH,
            INTERFACE,
            gio::Cancellable::NONE,
        )
        .map_err(|e| {
            BackendError::Unavailable(format!(
                "No compositor offering {BUS_NAME} on the session bus ({e}). \
                 gdctl-gui needs a GNOME session with mutter 51 or newer."
            ))
        })?;
        Ok(DisplayConfig { proxy })
    }

    pub fn current_state(&self) -> Result<DisplayState, BackendError> {
        read_state(&self.proxy)
    }

    /// `SetBacklight`, which is what `gdctl prefs -M <connector> -b <value>` calls.
    pub fn set_backlight(&self, connector: &str, value: i32) -> Result<(), BackendError> {
        let (serial, _) = backlights(&self.proxy);
        let params = Variant::tuple_from_iter([
            serial.to_variant(),
            connector.to_variant(),
            value.to_variant(),
        ]);
        call(&self.proxy, "SetBacklight", Some(&params))?;
        Ok(())
    }

    /// Poll the compositor: `GetCurrentState` costs about a millisecond, which
    /// buys hotplug reactivity and stays correct if a signal is missed.
    pub fn watch(&self, on_event: Rc<dyn Fn(Event)>) -> Result<Watch, BackendError> {
        let proxy = self.proxy.clone();
        let last = Rc::new(RefCell::new(String::new()));
        let id = glib::timeout_add_local(Duration::from_secs(2), {
            let last = Rc::clone(&last);
            move || {
                let key = match read_state(&proxy) {
                    Ok(state) => fingerprint(&state),
                    Err(_) => return glib::ControlFlow::Continue,
                };
                if *last.borrow() != key {
                    *last.borrow_mut() = key;
                    on_event(Event::Changed);
                }
                glib::ControlFlow::Continue
            }
        });
        Ok(Watch::new(id))
    }
}

fn call(
    proxy: &gio::DBusProxy,
    method: &str,
    params: Option<&Variant>,
) -> Result<Variant, BackendError> {
    proxy
        .call_sync(
            method,
            params,
            gio::DBusCallFlags::NONE,
            5000,
            gio::Cancellable::NONE,
        )
        .map_err(|e| BackendError::Failed(strip_dbus_error(&e.to_string())))
}

fn read_state(proxy: &gio::DBusProxy) -> Result<DisplayState, BackendError> {
    let reply = call(proxy, "GetCurrentState", None)?;

    let monitors = parse_monitors(&reply.child_value(1));
    let logical_monitors = parse_logical_monitors(&reply.child_value(2));
    let properties = parse_properties(&reply.child_value(3));
    let number = |name: &str| {
        properties
            .iter()
            .find(|(key, _)| key == name)
            .and_then(|(_, value)| {
                value
                    .get::<i32>()
                    .or_else(|| value.get::<u32>().map(|v| v as i32))
                    .or_else(|| value.get::<f64>().map(|rate| rate as i32))
            })
    };

    let (backlight_serial, backlights) = backlights(proxy);
    let monitors = monitors
        .into_iter()
        .map(|mut monitor| {
            monitor.backlight = backlights
                .iter()
                .find(|(connector, _)| *connector == monitor.connector)
                .map(|(_, info)| info.clone());
            monitor
        })
        .collect();

    Ok(DisplayState {
        serial: reply.child_value(0).get::<u32>().unwrap_or(0),
        backlight_serial,
        monitors,
        logical_monitors,
        layout_mode: number("layout-mode")
            .map(|mode| LayoutMode::from_dbus(mode as u32))
            .unwrap_or_default(),
        supports_layout_mode_change: boolean(&properties, "supports-changing-layout-mode"),
        apply_allowed: apply_allowed(proxy),
        session_is_x11: std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("x11"),
    })
}

/// Whether the compositor accepts a configuration at all: it refuses while
/// another client's change awaits confirmation.
fn apply_allowed(proxy: &gio::DBusProxy) -> bool {
    proxy
        .cached_property("ApplyMonitorsConfigAllowed")
        .and_then(|value| value.get::<bool>())
        .unwrap_or(true)
}

/// The `Backlight` property: `(u a{sv}...)`.
fn backlights(proxy: &gio::DBusProxy) -> (u32, Vec<(String, BacklightInfo)>) {
    let Some(value) = proxy.cached_property("Backlight") else {
        return (0, Vec::new());
    };
    let serial = value.child_value(0).get::<u32>().unwrap_or(0);
    let mut out = Vec::new();
    for index in 0..value.child_value(1).n_children() {
        let props = parse_properties(&value.child_value(1).child_value(index));
        let find = |name: &str| {
            props
                .iter()
                .find(|(key, _)| key == name)
                .and_then(|(_, value)| value.get::<i32>())
        };
        let connector = text(&props, "connector").unwrap_or_default();
        if connector.is_empty() {
            continue;
        }
        out.push((
            connector,
            BacklightInfo {
                min: find("min").unwrap_or(0),
                max: find("max").unwrap_or(100),
                value: find("value").unwrap_or(0),
                active: boolean(&props, "active"),
            },
        ));
    }
    (serial, out)
}

fn parse_monitors(value: &Variant) -> Vec<MonitorInfo> {
    let mut out = Vec::new();
    for index in 0..value.n_children() {
        let monitor = value.child_value(index);
        let spec = monitor.child_value(0);
        let modes = parse_modes(&monitor.child_value(1));
        let properties = parse_properties(&monitor.child_value(2));
        let number = |name: &str| {
            properties
                .iter()
                .find(|(key, _)| key == name)
                .and_then(|(_, value)| {
                    value
                        .get::<i32>()
                        .or_else(|| value.get::<f64>().map(|rate| rate as i32))
                })
        };
        out.push(MonitorInfo {
            connector: child_str(&spec, 0),
            vendor: text(&properties, "vendor").or_else(|| non_empty(child_str(&spec, 1))),
            product: text(&properties, "product").or_else(|| non_empty(child_str(&spec, 2))),
            serial: text(&properties, "serial").or_else(|| non_empty(child_str(&spec, 3))),
            display_name: text(&properties, "display-name").unwrap_or_default(),
            is_builtin: boolean(&properties, "is-builtin"),
            is_for_lease: boolean(&properties, "is-for-lease"),
            modes,
            color_mode: properties
                .iter()
                .find(|(key, _)| key == "color-mode")
                .and_then(|(_, value)| value.get::<u32>())
                .map(ColorMode::from_dbus)
                .unwrap_or(ColorMode::Default),
            supported_color_modes: parse_color_modes(&properties),
            rgb_range: properties
                .iter()
                .find(|(key, _)| key == "rgb-range")
                .and_then(|(_, value)| value.get::<u32>())
                .map(RgbRange::from_dbus)
                .unwrap_or(RgbRange::Auto),
            min_refresh: number("min-refresh-rate"),
            max_refresh: number("max-refresh-rate"),
            backlight: None,
        });
    }
    out
}

fn parse_modes(value: &Variant) -> Vec<ModeInfo> {
    let mut out = Vec::new();
    for index in 0..value.n_children() {
        let mode = value.child_value(index);
        let properties = parse_properties(&mode.child_value(6));
        let mut supported_scales: Vec<f64> = (0..mode.child_value(5).n_children())
            .filter_map(|i| mode.child_value(5).child_value(i).get::<f64>())
            .collect();
        if supported_scales.is_empty() {
            supported_scales.push(1.0);
        }
        out.push(ModeInfo {
            name: child_str(&mode, 0),
            width: child_i32(&mode, 1),
            height: child_i32(&mode, 2),
            refresh: child_f64(&mode, 3),
            preferred_scale: child_f64(&mode, 4),
            supported_scales,
            is_current: boolean(&properties, "is-current"),
            is_preferred: boolean(&properties, "is-preferred"),
            vrr: properties
                .iter()
                .find(|(key, _)| key == "refresh-rate-mode")
                .and_then(|(_, value)| value.str().map(|text| text == "variable"))
                .unwrap_or(false),
        });
    }
    out
}

fn parse_logical_monitors(value: &Variant) -> Vec<LogicalMonitorState> {
    let mut out = Vec::new();
    for index in 0..value.n_children() {
        let lm = value.child_value(index);
        let monitors = lm.child_value(5);
        let connectors = (0..monitors.n_children())
            .map(|m| child_str(&monitors.child_value(m), 0))
            .collect();
        out.push(LogicalMonitorState {
            connectors,
            x: child_i32(&lm, 0),
            y: child_i32(&lm, 1),
            scale: child_f64(&lm, 2),
            transform: Transform::from_dbus(lm.child_value(3).get::<u32>().unwrap_or(0)),
            is_primary: lm.child_value(4).get::<bool>().unwrap_or(false),
        });
    }
    out
}

/// `a{sv}` into a plain list of pairs.
fn parse_properties(value: &Variant) -> Vec<(String, Variant)> {
    let mut out = Vec::new();
    for index in 0..value.n_children() {
        let entry = value.child_value(index);
        if entry.n_children() < 2 {
            continue;
        }
        let name = entry.child_value(0);
        let key = name.str().unwrap_or_default().to_string();
        if key.is_empty() {
            continue;
        }
        // The value of an `a{sv}` entry is a variant container: what matters is
        // the value inside it, and `child_value` hands out the box.
        let boxed = entry.child_value(1);
        let value = match boxed.as_variant() {
            Some(inner) => inner,
            None => entry.child_value(1),
        };
        out.push((key, value));
    }
    out
}

fn parse_color_modes(properties: &[(String, Variant)]) -> Vec<ColorMode> {
    properties
        .iter()
        .find(|(key, _)| key == "supported-color-modes")
        .map(|(_, value)| {
            (0..value.n_children())
                .filter_map(|i| value.child_value(i).get::<u32>())
                .map(ColorMode::from_dbus)
                .collect()
        })
        .unwrap_or_else(|| vec![ColorMode::Default])
}

fn text(properties: &[(String, Variant)], name: &str) -> Option<String> {
    properties
        .iter()
        .find(|(key, _)| key == name)
        .and_then(|(_, value)| value.str())
        .map(str::to_string)
        .filter(|text| !text.is_empty())
}

fn boolean(properties: &[(String, Variant)], name: &str) -> bool {
    properties
        .iter()
        .find(|(key, _)| key == name)
        .and_then(|(_, value)| value.get::<bool>())
        .unwrap_or(false)
}

fn child_str(value: &Variant, index: usize) -> String {
    if index >= value.n_children() {
        return String::new();
    }
    value
        .child_value(index)
        .str()
        .map(str::to_string)
        .unwrap_or_default()
}

fn child_i32(value: &Variant, index: usize) -> i32 {
    value.child_value(index).get::<i32>().unwrap_or(0)
}

fn child_f64(value: &Variant, index: usize) -> f64 {
    value.child_value(index).get::<f64>().unwrap_or(1.0)
}

fn non_empty(text: String) -> Option<String> {
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

/// What the poller compares: any real change moves at least one of these.
fn fingerprint(state: &DisplayState) -> String {
    format!(
        "{}|{}|{}|{}|{}",
        state.serial,
        state.apply_allowed,
        state.layout_mode.dbus(),
        state.logical_monitors.len(),
        state.topology_key().join(",")
    )
}

/// Turn `GDBus.Error:org.freedesktop.DBus.Error.Failed: reason` into `reason`,
/// which is the part worth reading.
pub fn strip_dbus_error(text: &str) -> String {
    let trimmed = text.trim();
    if let Some((_, rest)) = trimmed.split_once(": ") {
        return rest.trim().to_string();
    }
    trimmed.to_string()
}
