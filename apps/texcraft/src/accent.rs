//! The desktop's accent colour, for Settings › Appearance › Accent colour (docs/design.md, Colour).
//!
//! - Linux: the desktop portal's Settings (`org.freedesktop.appearance` `accent-color`, an sRGB
//!   triple from 0 to 1; GNOME 47 and later, KDE Plasma, also inside Flatpak), read on a thread
//!   that then follows its `SettingChanged` signal.
//! - Windows: `UISettings`' accent colour, read at start and whenever the window gains focus.
//! - macOS: AppKit's `controlAccentColor` in sRGB, read at start and whenever the window gains
//!   focus.
//!
//! Every failure (no portal, an older desktop, no colour set) reads as no accent: TeXCraft's.

use egui::Color32;

/// The colour of an sRGB triple from 0 to 1. A channel outside that range, or not a number, is
/// how the portal says no colour is set.
pub fn from_unit(r: f64, g: f64, b: f64) -> Option<Color32> {
    let channel = |v: f64| (0.0..=1.0).contains(&v).then(|| (v * 255.0).round() as u8);
    Some(Color32::from_rgb(channel(r)?, channel(g)?, channel(b)?))
}

/// Reads the desktop's accent, and says when it changes.
pub struct DesktopAccent {
    #[cfg(target_os = "linux")]
    changes: std::sync::mpsc::Receiver<Option<Color32>>,
    /// The window had the keyboard focus last frame (a change is looked for when it comes back).
    #[cfg(any(windows, target_os = "macos"))]
    focused: bool,
    /// The colour read at start, until the first frame takes it.
    #[cfg(any(windows, target_os = "macos"))]
    first: Option<Option<Color32>>,
}

impl DesktopAccent {
    /// Starts reading; `wake` asks for a frame when the colour changes.
    #[cfg(target_os = "linux")]
    pub fn start(wake: egui::Context) -> Self {
        let (send, changes) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new().name("desktop-accent".into()).spawn(move || {
            if let Err(e) = portal::follow(&send, &wake) {
                log::info!("the desktop's accent colour: {e}");
            }
        });
        if let Err(e) = spawned {
            log::info!("the desktop's accent colour: {e}");
        }
        Self { changes }
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub fn start(_wake: egui::Context) -> Self {
        Self { focused: true, first: Some(read()) }
    }

    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    pub fn start(_wake: egui::Context) -> Self {
        Self {}
    }

    /// The colour, when it may have changed since the last call: `Some(None)` when there is none.
    #[cfg(target_os = "linux")]
    pub fn poll(&mut self, _ctx: &egui::Context) -> Option<Option<Color32>> {
        self.changes.try_iter().last()
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<Option<Color32>> {
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        let regained = focused && !self.focused;
        self.focused = focused;
        self.first.take().or_else(|| regained.then(read))
    }

    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    pub fn poll(&mut self, _ctx: &egui::Context) -> Option<Option<Color32>> {
        None
    }
}

#[cfg(windows)]
fn read() -> Option<Color32> {
    use windows::UI::ViewManagement::{UIColorType, UISettings};
    let settings = UISettings::new().map_err(|e| log::info!("the desktop's accent colour: {e}")).ok()?;
    let c = settings.GetColorValue(UIColorType::Accent).map_err(|e| log::info!("the desktop's accent colour: {e}")).ok()?;
    Some(Color32::from_rgb(c.R, c.G, c.B))
}

#[cfg(target_os = "macos")]
fn read() -> Option<Color32> {
    use objc2_app_kit::{NSColor, NSColorSpace};
    let color = NSColor::controlAccentColor().colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    from_unit(color.redComponent(), color.greenComponent(), color.blueComponent())
}

#[cfg(target_os = "linux")]
mod portal {
    use egui::Color32;
    use zbus::zvariant::{OwnedValue, Value};

    const NAMESPACE: &str = "org.freedesktop.appearance";
    const KEY: &str = "accent-color";

    /// The accent in the portal's value: `(ddd)`, also inside a variant (the older `Read`
    /// wraps its answer once more).
    pub fn parse(value: &Value<'_>) -> Option<Color32> {
        match value {
            Value::Value(inner) => parse(inner),
            Value::Structure(s) => match s.fields() {
                [Value::F64(r), Value::F64(g), Value::F64(b)] => super::from_unit(*r, *g, *b),
                _ => None,
            },
            _ => None,
        }
    }

    /// Sends the accent now, then each change, until the session bus goes away.
    pub fn follow(send: &std::sync::mpsc::Sender<Option<Color32>>, wake: &egui::Context) -> zbus::Result<()> {
        let bus = zbus::blocking::Connection::session()?;
        let proxy =
            zbus::blocking::Proxy::new(&bus, "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.portal.Settings")?;
        let now = proxy
            .call::<_, _, OwnedValue>("ReadOne", &(NAMESPACE, KEY))
            .or_else(|_| proxy.call::<_, _, OwnedValue>("Read", &(NAMESPACE, KEY)))
            .ok()
            .and_then(|v| parse(&v));
        log::info!("the desktop's accent colour: {now:?}");
        let _ = send.send(now);
        wake.request_repaint();
        // Listening only after the read: in the app, a call made while a signal stream waits
        // unread did not return.
        let changes = proxy.receive_signal("SettingChanged")?;
        for message in changes {
            let Ok((namespace, key, value)) = message.body().deserialize::<(String, String, OwnedValue)>() else { continue };
            if namespace == NAMESPACE && key == KEY {
                if send.send(parse(&value)).is_err() {
                    break;
                }
                wake.request_repaint();
            }
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use zbus::zvariant::Structure;

        fn triple(r: f64, g: f64, b: f64) -> Value<'static> {
            Value::Structure(Structure::from((r, g, b)))
        }

        #[test]
        fn a_triple_from_0_to_1_is_a_colour_and_outside_it_none() {
            let purple = parse(&triple(0.569, 0.255, 0.675)).expect("a colour");
            assert!(purple.b() > purple.g() && purple.r() > purple.g(), "{purple:?} is not purple");
            // Wrapped once more, as `Read` answers.
            assert_eq!(parse(&Value::Value(Box::new(triple(0.569, 0.255, 0.675)))), Some(purple));
            for unset in [triple(-1.0, -1.0, -1.0), triple(0.5, 1.5, 0.5), triple(f64::NAN, 0.0, 0.0)] {
                assert_eq!(parse(&unset), None, "{unset:?} is no colour");
            }
            assert_eq!(parse(&Value::from("blue")), None, "a string is no colour");
            assert_eq!(parse(&Value::Structure(Structure::from((0.5, 0.5)))), None, "two numbers are no colour");
        }
    }
}
