use super::*;

fn mode(width: i32, height: i32, hertz: u32) -> Mode { Mode { width, height, refresh: hertz * 1000, scan: Scan::Progressive, preferred: false, doubtful: false } }
fn preferred(mode: Mode) -> Mode { Mode { preferred: true, ..mode } }

#[test]
fn a_fast_display_that_prefers_60_hertz() {
    let modes = [mode(3840, 2160, 30), preferred(mode(2560, 1440, 60)), mode(2560, 1440, 165), mode(1920, 1080, 240)];
    assert_eq!(choose_mode(&modes, None, false), Some(2));
    assert_eq!(choose_mode(&modes, None, true), Some(2));
}

#[test]
fn sizes_that_are_too_slow() {
    let modes = [preferred(mode(3840, 2160, 30)), mode(1920, 1080, 60), mode(1280, 720, 60)];
    assert_eq!(choose_mode(&modes, None, false), Some(1));
    assert_eq!(choose_mode(&modes[..1], None, false), Some(0));
}

#[test]
fn nothing_is_preferred() {
    let modes = [mode(1024, 768, 75), mode(1920, 1080, 60), mode(2560, 1440, 60)];
    assert_eq!(choose_mode(&modes, None, false), Some(2));
    assert_eq!(choose_mode(&modes, Some((1920, 1080)), false), Some(1));
    assert_eq!(choose_mode(&modes, Some((1920, 1080)), true), Some(2));
    assert_eq!(choose_mode(&[], None, false), None);
}

#[test]
fn very_wide_displays() {
    let modes = [preferred(mode(3840, 1080, 60)), mode(5120, 1440, 120), mode(7680, 4320, 60)];
    assert_eq!(choose_mode(&modes, None, false), Some(1));
}

#[test]
fn doubtful_and_interlaced_modes() {
    let interlaced = Mode { scan: Scan::Interlaced, ..mode(1920, 1080, 60) };
    let made_up = Mode { doubtful: true, ..mode(3840, 2160, 60) };
    assert_eq!(choose_mode(&[made_up, interlaced, mode(1280, 720, 60)], None, false), Some(2));
    assert_eq!(choose_mode(&[made_up, mode(1280, 720, 60), preferred(interlaced)], None, false), Some(2));
    // KWin crashes with this one.
    assert_eq!(choose_mode(&[interlaced], None, false), Some(0));
    assert_eq!(choose_mode(&[made_up], None, false), Some(0));
}

#[test]
fn scales() {
    // A 14 inch laptop in Full HD, one in 4K, a 27 inch 4K monitor, a normal 24 inch one, and a 77 inch TV.
    assert_eq!(choose_scale((1920, 1080), (309, 174), Place::Laptop), 1.25);
    assert_eq!(choose_scale((3840, 2160), (309, 174), Place::Laptop), 2.5);
    assert_eq!(choose_scale((3840, 2160), (597, 336), Place::External), 1.7);
    assert_eq!(choose_scale((1920, 1080), (531, 299), Place::External), 1.0);
    assert_eq!(choose_scale((3840, 2160), (1700, 960), Place::External), 1.85);
    // Things stay large enough to leave some room, and unknown sizes are left alone.
    assert_eq!(choose_scale((1280, 800), (150, 94), Place::Laptop), 1.0);
    assert_eq!(choose_scale((3840, 2160), (0, 0), Place::External), 1.0);
}

#[test]
fn mirroring() {
    assert_eq!(mirror((1920, 1080), 1.0, (3840, 2160)), (2.0, (0, 0)));
    assert_eq!(mirror((1920, 1200), 1.0, (1920, 1080)), (0.9, (96, 0)));
}
