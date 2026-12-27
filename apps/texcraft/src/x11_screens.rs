//! On X11, has winit see a screen plugged in or out.
//!
//! winit keeps the list of screens, and renews it when the X server's RandR extension says they
//! changed; but it asks for those events in a way that has Xlib drop them, so a projector plugged in
//! while TeXCraft runs is never listed. It also renews the list when the desktop's resources
//! change (a `RESOURCE_MANAGER` property), on any window it listens to: this thread hears the
//! screens' events on a connection of its own, and touches that property on TeXCraft's window only,
//! where nothing else reads it.

use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::randr::{ConnectionExt as _, NotifyMask};
use x11rb::protocol::xproto::{AtomEnum, PropMode};
use x11rb::wrapper::ConnectionExt as _;

/// Follows the screens for the X11 window `window`, until the program ends or the connection does.
pub(crate) fn follow(window: u32, ctx: egui::Context) {
    let run = move || {
        if let Err(e) = listen(window, &ctx) {
            log::warn!("following the screens: {e}");
        }
    };
    if let Err(e) = std::thread::Builder::new().name("texcraft-screens".to_owned()).spawn(run) {
        log::warn!("following the screens: {e}");
    }
}

fn listen(window: u32, ctx: &egui::Context) -> Result<(), Box<dyn std::error::Error>> {
    let (x, screen) = x11rb::connect(None)?;
    let root = x.setup().roots.get(screen).ok_or("the display has no root window")?.root;
    x.randr_select_input(root, NotifyMask::SCREEN_CHANGE)?.check()?;
    loop {
        if matches!(x.wait_for_event()?, Event::RandrScreenChangeNotify(_)) {
            x.change_property8(PropMode::REPLACE, window, AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING, &[])?.check()?;
            ctx.request_repaint();
        }
    }
}
