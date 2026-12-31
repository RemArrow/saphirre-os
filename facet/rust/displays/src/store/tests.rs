use super::*;
use crate::file::Outside;
use crate::modes::Timings;
use std::cell::Cell;

fn mode(width: i32, height: i32) -> Offered { Offered { mode: Modeline { width, height, refresh: 60000, ..Modeline::default() }, is_removed: false } }

fn display<'a>(edid: &str, connector: &str, modes: &'a [Offered]) -> Display<'a> {
    Display {
        name: Name { edid: edid.into(), hash: format!("hash of {edid}").as_str().into(), path: Text::default(), connector: connector.into() },
        is_relevant: true,
        is_internal: connector.starts_with("eDP"),
        can_be_off: true,
        dims_by_itself: false,
        has_broken_ddc: false,
        panel: 0,
        scale: 1.0,
        size: (600, 340),
        native: None,
        average_brightness: 200.0,
        modes,
    }
}

fn names() -> impl Fn() -> Text {
    let number = Cell::new(0);
    move || {
        number.set(number.get() + 1);
        format!("name {}", number.get()).as_str().into()
    }
}

fn read(file: &str) -> Option<Store> { Store::read(file.as_bytes(), &Outside { timings: &|_, _, _, _| Timings::default(), complain: &|_| () }) }

/// Asks, and gives everybody what the store says.
fn connect(store: &mut Store, displays: &[Display], is_lid_closed: bool) -> (Answer, Vec<(Settings, Spot)>) {
    let answer = store.query(displays, is_lid_closed, &names());
    if answer == Answer::New {
        store.invent(displays, &[], is_lid_closed, true);
    }
    let mut all: Vec<_> = store.configs().iter().map(|c| (c.display, c.settings.clone(), c.spot.clone())).collect();
    all.sort_by_key(|(display, ..)| *display);
    (answer, all.into_iter().map(|(_, settings, spot)| (settings, spot)).collect())
}

#[test]
fn a_display_is_known_at_every_port() {
    let modes = [mode(1920, 1080), mode(3840, 2160)];
    let (mut store, names) = (Store::default(), names());
    let (answer, mut now) = connect(&mut store, &[display("A", "DP-1", &modes)], false);
    assert_eq!((answer, now.len()), (Answer::New, 1));
    now[0].0.values.scale = Maybe::Yes(1.75);
    now[0].0.values.mode = Maybe::Yes(modes[0].mode);
    assert!(store.remember(&[display("A", "DP-1", &modes)], now, false, &names));

    let mut store = read(&store.write()).unwrap();
    let (answer, now) = connect(&mut store, &[display("A", "HDMI-A-2", &modes)], false);
    assert_eq!((answer, now[0].0.values.scale.get()), (Answer::Known, Some(1.75)));
    assert_eq!(store.configs()[0].mode, modes[0].mode);
    // If it can't do that any more, it gets another one.
    connect(&mut store, &[display("A", "HDMI-A-2", &modes[1..])], false);
    assert_eq!(store.configs()[0].mode, modes[1].mode);
}

#[test]
fn which_ones_will_be_on() {
    let modes = [mode(1920, 1080)];
    let headset = Display { is_relevant: false, ..display("H", "DP-7", &modes) };
    let all = [display("A", "eDP-1", &modes), headset, display("B", "DP-2", &modes)];
    let mut store = Store::default();
    assert_eq!(store.expected(&all, false), None);
    let (_, mut now) = connect(&mut store, &[all[0].clone(), all[2].clone()], false);
    now[0].1.is_enabled = false;
    store.remember(&[all[0].clone(), all[2].clone()], now, false, &names());
    assert_eq!(store.expected(&all, false), Some(vec![false, false, true]));
    // Never with these, or not with a closed lid
    assert_eq!((store.expected(&all[..1], false), store.expected(&all, true), store.expected(&[], false)), (None, None, None));
    assert_eq!(connect(&mut store, &all, false).0, Answer::Known);
}

#[test]
fn only_what_has_worked_is_saved() {
    let modes = [mode(1920, 1080), mode(3840, 2160)];
    let (one, both) = ([display("A", "eDP-1", &modes)], [display("A", "eDP-1", &modes), display("B", "DP-2", &modes)]);
    let (mut store, names) = (Store::default(), names());
    let (_, mut now) = connect(&mut store, &one, false);
    now[0].0.values.mode = Maybe::Yes(modes[0].mode);
    assert!(store.remember(&one, now.clone(), false, &names));
    assert!(!store.settle(true), "nobody tries anything");

    for has_worked in [false, true] {
        let old = store.write();
        store.try_out();
        now[0].0.values.mode = Maybe::Yes(modes[1].mode);
        assert!(!store.remember(&one, now.clone(), false, &names));
        store.try_out();
        let (answer, more) = connect(&mut store, &both, false);
        assert_eq!(answer, Answer::New);
        assert!(!store.remember(&both, more, false, &names));
        // Who asks meanwhile hears of the new ones.
        assert_eq!(connect(&mut store, &one, false).1[0].0.values.mode, Maybe::Yes(modes[1].mode));
        assert_eq!(store.write(), old);
        assert_eq!(store.settle(has_worked), has_worked);
        assert_eq!(store.write() == old, !has_worked);
        let expected = if has_worked { (modes[1].mode, Answer::Known) } else { (modes[0].mode, Answer::New) };
        assert_eq!(connect(&mut store, &one, false).1[0].0.values.mode, Maybe::Yes(expected.0));
        assert_eq!(connect(&mut store, &both, false).0, expected.1);
    }
}

#[test]
fn two_that_look_alike_are_told_apart_by_the_port() {
    let modes = [mode(1920, 1080)];
    let both = [display("A", "DP-1", &modes), display("A", "DP-2", &modes)];
    let mut store = Store::default();
    let (_, mut now) = connect(&mut store, &both, false);
    assert_eq!([now[0].1.position, now[1].1.position], [(0, 0), (1920, 0)]);
    now[0].0.values.brightness = Maybe::Yes(0.25);
    store.remember(&both, now, false, &names());
    let swapped = [both[1].clone(), both[0].clone()];
    let (answer, now) = connect(&mut store, &swapped, false);
    assert_eq!(answer, Answer::Known);
    assert_eq!([now[0].0.values.brightness.get(), now[1].0.values.brightness.get()], [Some(1.0), Some(0.25)]);
}

#[test]
fn a_closed_lid_leaves_no_gap() {
    let modes = [mode(1920, 1080)];
    let both = [display("A", "eDP-1", &modes), display("B", "DP-2", &modes)];
    let mut store = Store::default();
    let (_, mut now) = connect(&mut store, &both, false);
    now[0].0.values.scale = Maybe::Yes(1.5);
    now[1].1.position = (1280, 0);
    store.remember(&both, now, false, &names());
    let (answer, now) = connect(&mut store, &both, true);
    assert_eq!(answer, Answer::LidClosed);
    assert_eq!([(now[0].1.is_enabled, now[0].1.position), (now[1].1.is_enabled, now[1].1.position)], [(false, (0, 0)), (true, (0, 0))]);
    // One that stands upright takes less of the width.
    let (_, mut now) = connect(&mut store, &both, false);
    now[0].0.values.transform = Maybe::Yes(1);
    now[1].1.position = (720, 0);
    store.remember(&both, now, false, &names());
    assert_eq!(connect(&mut store, &both, true).1[1].1.position, (0, 0));
    // Alone, it stays on.
    let (_, now) = connect(&mut store, &both[..1], true);
    assert!(now[0].1.is_enabled);
}

#[test]
fn a_closed_lid_puts_nobody_on_top_of_another() {
    let modes = [mode(1920, 1080)];
    let all = [display("A", "DP-1", &modes), display("B", "DP-2", &modes), display("C", "eDP-1", &modes), display("D", "DP-3", &modes)];
    let mut store = Store::default();
    let mut closed = |places: [(i32, i32); 4], source: &str| {
        let (_, mut now) = connect(&mut store, &all, false);
        now.iter_mut().zip(places).for_each(|((_, spot), place)| spot.position = place);
        now[3].1.source = source.into();
        store.remember(&all, now, false, &names());
        let (_, now) = connect(&mut store, &all, true);
        [0, 1, 3].map(|i| now[i].1.position)
    };
    // In a row, whoever is asked first
    assert_eq!(closed([(3840, 0), (1920, 0), (0, 0), (5760, 0)], ""), [(1920, 0), (0, 0), (3840, 0)]);
    // Two above, and one next to it
    let places = [(0, 0), (1920, 0), (0, 1080), (1920, 1080)];
    assert_eq!(closed(places, ""), [places[0], places[1], places[3]]);
    // One shows the same as another.
    assert_eq!(closed([(1920, 0), (3840, 0), (0, 0), (1920, 0)], "A"), [(0, 0), (1920, 0), (0, 0)]);
}

#[test]
fn a_new_one_comes_to_the_right_of_those_that_are_known() {
    let modes = [mode(1920, 1080)];
    let (a, b, new) = (display("A", "DP-1", &modes), display("B", "DP-2", &modes), display("C", "DP-3", &modes));
    let mut store = Store::default();
    let known = [a.clone(), b.clone()];
    let (_, mut now) = connect(&mut store, &known, false);
    now[0].1.position = (1920, 100);
    now[1].1.position = (0, 0);
    store.remember(&known, now, false, &names());
    let (answer, now) = connect(&mut store, &[new, a, b], false);
    assert_eq!(answer, Answer::New);
    assert_eq!(now.iter().map(|(_, s)| (s.position, s.priority)).collect::<Vec<_>>(), [((3840, 100), 2), ((1920, 100), 0), ((0, 0), 1)]);
}

#[test]
fn nothing_for_displays_that_nobody_looks_at() {
    let modes = [mode(1920, 1080)];
    let headset = Display { is_relevant: false, ..display("A", "DP-1", &modes) };
    let mut store = Store::default();
    assert_eq!(connect(&mut store, std::slice::from_ref(&headset), false).0, Answer::NoDisplays);
    assert!(!store.remember(&[headset], vec![Default::default()], false, &names()));
    assert!(store.known.is_empty());
}

#[test]
fn a_broken_file_loses_only_what_is_broken() {
    assert!(read("[").is_none());
    for nothing in ["[]", "{}", r#"[{"name": "outputs", "data": []}]"#, r#"[{"name": "outputs", "data": 1}, {"name": "setups", "data": []}]"#] {
        assert!(read(nothing).is_some_and(|s| s.known.is_empty() && s.setups.is_empty()), "{nothing}");
    }
    let store = read(r#"[{"name": "outputs", "data": [
        {"scale": 2},
        {"connectorName": "A", "scale": 9, "brightness": 3, "overscan": 101, "uuid": "same", "transform": "Rotated90"},
        {"connectorName": "A"},
        {"connectorName": "B", "scale": 1.5, "uuid": "same", "mode": {"width": 800, "height": 600, "refreshRate": 60000}}
    ]}, {"name": "setups", "data": [
        {"outputs": [{"enabled": true, "outputIndex": 0, "position": {"x": 0, "y": 0}}]},
        {"outputs": [{"enabled": true, "outputIndex": 3, "position": {"x": 5, "y": 6}, "replicationSource": "same"}]},
        {"outputs": [{"enabled": true, "outputIndex": 3, "position": {"x": 7, "y": 8}}]},
        {"outputs": [{"enabled": false, "outputIndex": 1, "position": {"x": 0, "y": 0}}]},
        {"outputs": [{"enabled": true, "outputIndex": 1, "position": {"x": 1000001, "y": 0}}]}
    ]}]"#).unwrap();
    let [a, b] = &store.known[..] else { panic!("{:?}", store.known) };
    let values = &a.settings.values;
    assert_eq!((values.scale.get(), values.brightness.get(), values.overscan.get(), values.transform.get()), (None, Some(1.0), None, Some(1)));
    assert_eq!((a.settings.uuid.clone(), b.settings.uuid.clone()), (None, Some("same".into())));
    assert!(b.old_mode.is_some() && store.write().contains("\"refreshRate\": 60000"));
    let [setup] = &store.setups[..] else { panic!("{:?}", store.setups) };
    assert_eq!(setup.spots, [(1, Spot { position: (5, 6), is_enabled: true, priority: i32::MAX, source: Text::default() })]);
}

#[test]
fn nonsense_does_not_stop_anybody() {
    let modes = [mode(i32::MAX, i32::MIN), mode(0, 0)];
    let both = [display("A", "eDP-1", &modes), display("B", "DP-2", &modes)];
    let mut store = Store::default();
    let (_, mut now) = connect(&mut store, &both, false);
    for (number, (settings, spot)) in now.iter_mut().enumerate() {
        settings.values.scale = Maybe::Yes(1e-300);
        *spot = Spot { position: ([i32::MIN, i32::MAX][number], i32::MAX), priority: i32::MAX, ..spot.clone() };
    }
    store.remember(&both, now, false, &names());
    connect(&mut store, &both, true);
    connect(&mut store, &[both[0].clone(), both[1].clone(), display("C", "DP-3", &modes)], false);
    // Even if there is no mode at all
    connect(&mut store, &[display("D", "DP-4", &[])], false);
}
