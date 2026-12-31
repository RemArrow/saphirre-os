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
    let one = Shown { uuid: &[1], source: &[], scale: 1.0, size: (1920, 1200), enabled: true };
    let copy = Shown { uuid: &[2], source: &[1], scale: 2.0, size: (1920, 1080), enabled: true };
    assert_eq!(mirrors(&[copy, one]), [Some((0.9, (96, 0))), Some((1.0, (0, 0)))]);
    // The other one is off or not there, or it's the display itself, or nobody has a name yet.
    assert_eq!(mirrors(&[copy, Shown { enabled: false, ..one }]), [Some((2.0, (0, 0))), None]);
    assert_eq!(mirrors(&[Shown { uuid: &[1], ..copy }, Shown { uuid: &[3], ..one }]), [Some((2.0, (0, 0))), Some((1.0, (0, 0)))]);
    assert_eq!(mirrors(&[Shown { source: &[], ..copy }, Shown { uuid: &[], ..one }]), [Some((2.0, (0, 0))), Some((1.0, (0, 0)))]);
}

#[test]
fn impossible_timings() {
    use crate::json::Value;
    use crate::modes::{Modeline, Timings};
    let full_hd = Timings { clock: 148_500, hdisplay: 1920, htotal: 2200, vdisplay: 1080, vtotal: 1125, ..Timings::default() };
    assert_eq!((full_hd.refresh(), full_hd.is_real()), (60_000, true));
    let too_fast = Timings { clock: 1 << 26, hdisplay: 100, htotal: 125, vdisplay: 100, vtotal: 125, ..full_hd };
    assert_eq!((too_fast.refresh(), too_fast.is_real()), (0, false));
    for wrong in [Timings::default(), Timings { clock: 0, ..full_hd }, Timings { hdisplay: 0, ..full_hd }, Timings { vtotal: 1079, ..full_hd }, Timings { clock: 1, vscan: 500, ..full_hd }] {
        assert!(!wrong.is_real(), "{wrong:?}");
    }
    let read = |text: &str| Modeline::read(Value::read(text.as_bytes()).unwrap().object().unwrap());
    assert_eq!(read(r#"{"cvt":{"clock":1}}"#), None);
    assert_eq!(read(r#"{"cvt":{"clock":67108864,"hdisplay":100,"htotal":125,"vdisplay":100,"vtotal":125}}"#), None);
    let mode = read(r#"{"cvt":{"clock":148500,"hdisplay":1920,"htotal":2200,"vdisplay":1080,"vtotal":1125},"flags":8}"#);
    assert_eq!(mode, Modeline::exact(full_hd, 8));
    assert_eq!(mode.map(|mode| (mode.width, mode.height, mode.refresh)), Some((1920, 1080, 60_000)));

    // Numbers that are too large by a multiple of 65536, or too small, don't become others that fit.
    let all = r#"{"cvt":{"clock":148500,"hdisplay":1920,"hsyncStart":2008,"hsyncEnd":2052,"htotal":2200,"hskew":0,"vdisplay":1080,"vsyncStart":1084,"vsyncEnd":1089,"vtotal":1125,"vscan":0}}"#;
    assert!(read(all).is_some());
    for (name, value) in [("hdisplay", 1920), ("hsyncStart", 2008), ("hsyncEnd", 2052), ("htotal", 2200), ("hskew", 0), ("vdisplay", 1080), ("vsyncStart", 1084), ("vsyncEnd", 1089), ("vtotal", 1125), ("vscan", 0)] {
        for wrong in [value + 65536, value - 65536] {
            assert_eq!(read(&all.replace(&format!(r#""{name}":{value}"#), &format!(r#""{name}":{wrong}"#))), None, "{name} {wrong}");
        }
    }
}
