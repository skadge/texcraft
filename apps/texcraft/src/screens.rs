//! The screens connected, for the presenter view (issue #76): winit lists them, and egui's own
//! interface, which `texcraft-ui-egui` uses, does not.

use std::collections::HashMap;

use texcraft_ui_egui::Screen;

type Key = (String, [i32; 2]);

/// Reads winit's list and leaves out what is no longer connected.
///
/// On Wayland winit (at the suite's rev) lists a screen there from the start twice, and takes only
/// one of the two out when it is unplugged: the other would stay for good. A screen listed fewer
/// times than before was unplugged, so what is left of it is a leftover.
#[derive(Default)]
pub(crate) struct Screens {
    /// How many times each screen was listed last time, and how many of those are leftovers.
    listed: HashMap<Key, (usize, usize)>,
    /// On X11, the changes are followed ([`crate::x11_screens`]) once the window is there.
    #[cfg(target_os = "linux")]
    follows: bool,
}

impl Screens {
    /// The screens in winit's order, which `egui::ViewportCommand::SetMonitor` counts in. winit
    /// keeps the list on X11 and Wayland, and asks the system for it elsewhere, which takes
    /// microseconds: it is read each frame, so a screen plugged in or out is seen at once.
    pub(crate) fn list(&mut self, ctx: &egui::Context, frame: &eframe::Frame) -> Vec<Screen> {
        let Some(window) = frame.winit_window() else { return Vec::new() };
        #[cfg(target_os = "linux")]
        if !std::mem::replace(&mut self.follows, true)
            && craft_window::policy::Backend::from_env() == craft_window::policy::Backend::X11
            && let Ok(id) = u32::try_from(u64::from(window.id()))
        {
            crate::x11_screens::follow(id, ctx.clone());
        }
        let current = window.current_monitor();
        let listed = window.available_monitors().enumerate().map(|(index, m)| Screen {
            index,
            opens_at: index,
            name: m.name().unwrap_or_default(),
            position: m.position().into(),
            size: m.size().into(),
            current: current.as_ref() == Some(&m),
        });
        self.connected(listed.collect())
    }

    /// Those of `listed` that are connected, each once.
    fn connected(&mut self, listed: Vec<Screen>) -> Vec<Screen> {
        let key = |s: &Screen| (s.name.clone(), s.position);
        let mut counts: HashMap<Key, usize> = HashMap::new();
        for s in &listed {
            *counts.entry(key(s)).or_default() += 1;
        }
        self.listed = counts
            .into_iter()
            .map(|(key, count)| {
                let (before, left) = self.listed.get(&key).copied().unwrap_or_default();
                (key, (count, if count < before { count } else { left }))
            })
            .collect();
        let mut out: Vec<Screen> = Vec::new();
        for s in listed {
            if self.listed.get(&key(&s)).is_none_or(|(count, left)| count <= left) {
                continue;
            }
            // Of several, the last: one plugged in again is listed after its leftover.
            match out.iter_mut().find(|o| key(o) == key(&s)) {
                Some(o) => *o = Screen { current: s.current || o.current, ..s },
                None => out.push(s),
            }
        }
        // The list a window is opened by has each once and no leftover, the last plugged in last.
        out.sort_by_key(|s| s.index);
        for (i, s) in out.iter_mut().enumerate() {
            s.opens_at = i;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// winit's list for `names`, in that order, each at a place of its own.
    fn listed(names: &[&str]) -> Vec<Screen> {
        let at = |name: &str| i32::from(name.as_bytes()[0]) * 100;
        let screen = |(index, name): (usize, &&str)| Screen {
            index,
            opens_at: index,
            name: (*name).to_owned(),
            position: [at(name), 0],
            size: [1920, 1080],
            current: *name == "A",
        };
        names.iter().enumerate().map(screen).collect()
    }

    /// The lists winit gives on Wayland as a screen there from the start is unplugged, plugged in
    /// again, and unplugged once more; and one plugged in later.
    #[test]
    fn a_screen_unplugged_is_gone_though_winit_still_lists_it_and_comes_back() {
        let mut screens = Screens::default();
        let mut shown = |names: &[&str]| screens.connected(listed(names)).iter().map(|s| (s.name.clone(), s.index)).collect::<Vec<_>>();
        let named = |list: &[(&str, usize)]| list.iter().map(|(n, i)| ((*n).to_owned(), *i)).collect::<Vec<_>>();
        assert_eq!(shown(&["A", "B", "A", "B"]), named(&[("A", 2), ("B", 3)]));
        assert_eq!(shown(&["A", "A", "B"]), named(&[("A", 1)]), "the leftover of the screen unplugged is shown");
        assert_eq!(shown(&["A", "A", "B", "B"]), named(&[("A", 1), ("B", 3)]), "the screen did not come back");
        assert_eq!(shown(&["A", "A", "B"]), named(&[("A", 1)]));
        assert_eq!(shown(&["A", "A", "B", "C"]), named(&[("A", 1), ("C", 3)]));
        // Both unplugged in turn, then A plugged in again: last, though its leftover is first.
        let mut screens = Screens::default();
        let mut last = Vec::new();
        for names in [
            &["A", "B", "A", "B"][..],
            &["B", "A", "B"],
            &["B", "A", "B", "A"],
            &["A", "B", "A"],
            &["A", "B", "A", "B"],
            &["A", "B", "B"],
            &["A", "B", "B", "A"],
        ] {
            last = screens.connected(listed(names));
        }
        assert_eq!(last.iter().map(|s| (s.name.as_str(), s.index, s.opens_at)).collect::<Vec<_>>(), [("B", 2, 0), ("A", 3, 1)]);
    }
}
