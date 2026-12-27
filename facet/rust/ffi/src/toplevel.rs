use facet_geometry::Rect;
use facet_placement::Gravity;
use facet_placement::commit::{Commit, Committed};
use facet_policy::toplevel::{self, Size};
use facet_policy::x11::Decoration;

/// Negative numbers stand for nothing.
fn some(number: i32) -> Option<i32> { (number >= 0).then_some(number) }

#[unsafe(no_mangle)]
extern "C" fn facet_toplevel_kind(role: i32) -> i32 { toplevel::kind(role) }

#[unsafe(no_mangle)]
extern "C" fn facet_toplevel_focusable(role: i32, asks: bool, ready: bool) -> bool { toplevel::focusable(some(role).map(toplevel::kind), asks, ready) }

#[unsafe(no_mangle)]
extern "C" fn facet_toplevel_movable(kind: i32, special: bool, fixed: bool, enabled: bool) -> bool { toplevel::movable(kind, special, fixed, enabled) }

#[unsafe(no_mangle)]
extern "C" fn facet_toplevel_resizable(kind: i32, special: bool, fullscreen: bool, fixed: bool, least: &Size, most: &Size) -> bool {
    toplevel::resizable(kind, special, fullscreen, fixed, *least, *most)
}

#[unsafe(no_mangle)]
extern "C" fn facet_toplevel_maximizable(kind: i32, resizable: bool, restore: i32, full: i32) -> bool {
    toplevel::maximizable(kind, resizable, restore, full)
}

#[unsafe(no_mangle)]
extern "C" fn facet_toplevel_minimizable(kind: i32, special: bool, transient: bool, allowed: bool) -> bool {
    toplevel::minimizable(kind, special, transient, allowed)
}

#[unsafe(no_mangle)]
extern "C" fn facet_toplevel_decoration(policy: i32, plugin: bool, fullscreen: bool, shadows: bool, wish: i32, old_wish: i32) -> Decoration {
    toplevel::decoration(policy, plugin, fullscreen, shadows, some(wish), some(old_wish))
}

#[unsafe(no_mangle)]
extern "C" fn facet_toplevel_told(frame: Decoration) -> i32 { toplevel::told(frame) }

#[unsafe(no_mangle)]
extern "C" fn facet_toplevel_inside(size: &Size, frame: &Size) -> Size { toplevel::inside(*size, *frame) }

#[unsafe(no_mangle)]
extern "C" fn facet_toplevel_commit(commit: &Commit) -> Committed { commit.place() }

#[unsafe(no_mangle)]
extern "C" fn facet_gravity_apply(gravity: Gravity, window: &Rect<f64>, bounds: &Rect<f64>) -> Rect<f64> { gravity.apply(window, bounds) }
