// SPDX-FileCopyrightText: 2014 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2015 Martin Flöser <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the compositor draws to, and which parts of the Wayland protocol a program gets to see.

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    pub drm: bool,
    pub x11: bool,
    pub wayland: bool,
    pub nothing: bool,
    /// There is a server of this kind already, says the environment.
    pub in_wayland: bool,
    pub in_x11: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    /// The graphics card itself.
    Drm,
    /// A window of an X server.
    X11,
    /// A window of another compositor.
    Wayland,
    /// Memory only, for tests and for access from afar.
    Virtual,
}

impl Options {
    /// What the user asks for. If there is a server already, a window in there is what fits otherwise.
    pub fn backend(&self) -> Backend {
        if self.drm {
            Backend::Drm
        } else if self.x11 {
            Backend::X11
        } else if self.wayland {
            Backend::Wayland
        } else if self.nothing {
            Backend::Virtual
        } else if self.in_wayland {
            Backend::Wayland
        } else if self.in_x11 {
            Backend::X11
        } else {
            Backend::Drm
        }
    }
}

/// A program that asks which protocols there are.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Client {
    pub xwayland: bool,
    pub input_method: bool,
    pub sandboxed: bool,
}

/// With these a program can watch or control others, or get out of its sandbox. The last two are open to everybody in KWin's
/// original, and with either of them a program can turn the screens off as often as it likes.
const RESTRICTED: [&str; 9] = [
    "org_kde_plasma_window_management", "org_kde_kwin_fake_input", "zkde_screencast_unstable_v1", "org_kde_plasma_activation_feedback",
    "kde_lockscreen_overlay_v1", "wp_security_context_manager_v1", "ext_data_control_manager_v1", "kde_output_management_v2",
    "org_kde_kwin_dpms_manager",
];
const INPUT_METHOD: [&str; 2] = ["zwp_input_panel_v1", "zwp_input_method_v1"];
const XWAYLAND: [&str; 2] = ["zwp_xwayland_keyboard_grab_manager_v1", "xwayland_shell_v1"];

impl Client {
    pub fn sees(&self, protocol: &str) -> bool {
        if !self.xwayland && XWAYLAND.contains(&protocol) {
            return false;
        }
        self.input_method || !INPUT_METHOD.contains(&protocol) && !(self.sandboxed && RESTRICTED.contains(&protocol))
    }
}

/// Whether programs may tell by timelines when their pictures are ready. Linux 6.6 can do that, but it was broken until 6.6.19 and in 6.7, see
/// <https://lists.freedesktop.org/archives/dri-devel/2024-January/439101.html>.
pub fn has_timelines(linux: (u32, u32, u32)) -> bool { linux >= (6, 6, 19) && (linux.0, linux.1) != (6, 7) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backends() {
        let none = Options::default();
        assert_eq!(none.backend(), Backend::Drm);
        assert_eq!(Options { in_x11: true, ..none }.backend(), Backend::X11);
        assert_eq!(Options { in_x11: true, in_wayland: true, ..none }.backend(), Backend::Wayland);
        assert_eq!(Options { in_wayland: true, nothing: true, ..none }.backend(), Backend::Virtual);
        assert_eq!(Options { x11: true, wayland: true, nothing: true, ..none }.backend(), Backend::X11);
        assert_eq!(Options { drm: true, x11: true, ..none }.backend(), Backend::Drm);
    }

    #[test]
    fn protocols() {
        let any = Client::default();
        let (sandboxed, keyboard) = (Client { sandboxed: true, ..any }, Client { input_method: true, ..any });
        assert!(any.sees("wl_compositor") && sandboxed.sees("wl_compositor"));
        for name in RESTRICTED {
            assert!(any.sees(name) && !sandboxed.sees(name));
        }
        assert!(!any.sees("zwp_input_method_v1") && keyboard.sees("zwp_input_method_v1"));
        assert!(!keyboard.sees("xwayland_shell_v1") && Client { xwayland: true, ..any }.sees("xwayland_shell_v1"));
        assert!(Client { sandboxed: true, ..keyboard }.sees("org_kde_kwin_fake_input"));
    }

    #[test]
    fn timelines() {
        assert_eq!([(6, 5, 99), (6, 6, 18), (6, 6, 19), (6, 7, 30), (6, 8, 0), (7, 7, 0), (5, 20, 0)].map(has_timelines), [false, false, true, false, true, true, false]);
    }
}
