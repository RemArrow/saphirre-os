use crate::{Out, room, slice};
use facet_displays::curve::{self, Point};
use facet_displays::file::Outside;
use facet_displays::json::Text;
use facet_displays::modes::{Modeline, Offered, Timings};
use facet_displays::quirks;
use facet_displays::store::{Answer, Config, Display, Hint, Name, Settings, Spot, Store, Values};
use std::ffi::c_void;
use std::ptr::null;

/// A list, or nothing at all
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Many<T> {
    data: *const T,
    len: usize,
    is_known: bool,
}

impl<T: Clone> Many<T> {
    fn of(all: Option<&[T]>) -> Self { all.map_or(Self { data: null(), len: 0, is_known: false }, |all| Self { data: all.as_ptr(), len: all.len(), is_known: true }) }

    /// # Safety
    /// See [`slice`].
    unsafe fn get<'a>(&self) -> Option<&'a [T]> { self.is_known.then(|| unsafe { slice(self.data, self.len) }) }

    /// # Safety
    /// See [`slice`].
    unsafe fn copy(&self) -> Option<Vec<T>> { unsafe { self.get() }.map(<[T]>::to_vec) }
}

/// # Safety
/// See [`slice`].
unsafe fn text(from: &Many<u16>) -> Text { Text(unsafe { from.copy() }.unwrap_or_default()) }

#[repr(C)]
pub struct Connected {
    edid: Many<u16>,
    hash: Many<u16>,
    path: Many<u16>,
    connector: Many<u16>,
    modes: Many<Offered>,
    scale: f64,
    average_brightness: f64,
    size: [i32; 2],
    /// 0 if nobody knows it
    native: [i32; 2],
    panel: u32,
    is_relevant: bool,
    is_internal: bool,
    can_be_off: bool,
    dims_by_itself: bool,
    has_broken_ddc: bool,
}

#[repr(C)]
pub struct State {
    values: Values,
    uuid: Many<u16>,
    profile: Many<u16>,
    hdr_profile: Many<u16>,
    source: Many<u16>,
    custom_modes: Many<Modeline>,
    curve: Many<Point>,
    position: [i32; 2],
    priority: i32,
    is_enabled: bool,
}

#[repr(C)]
pub struct Wanted {
    state: State,
    mode: Modeline,
    display: usize,
    is_new: bool,
}

/// Writes the 36 letters of a new name.
type NewUuid = extern "C" fn(&mut [u16; 36]);

fn uuid(new: NewUuid) -> impl Fn() -> Text {
    move || {
        let mut letters = [0; 36];
        new(&mut letters);
        Text(letters.into())
    }
}

/// # Safety
/// `from` must point to `len` displays, and everything that they point to must be there.
unsafe fn displays<'a>(from: *const Connected, len: usize) -> Vec<Display<'a>> {
    let one = |d: &Connected| Display {
        name: unsafe { Name { edid: text(&d.edid), hash: text(&d.hash), path: text(&d.path), connector: text(&d.connector) } },
        is_relevant: d.is_relevant,
        is_internal: d.is_internal,
        can_be_off: d.can_be_off,
        dims_by_itself: d.dims_by_itself,
        has_broken_ddc: d.has_broken_ddc,
        panel: d.panel,
        scale: d.scale,
        size: d.size.into(),
        native: Some(d.native.into()).filter(|(width, _)| *width > 0),
        average_brightness: d.average_brightness,
        modes: unsafe { d.modes.get() }.unwrap_or_default(),
    };
    unsafe { slice(from, len) }.iter().map(one).collect()
}

#[unsafe(no_mangle)]
extern "C" fn facet_displays_new() -> Box<Store> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_displays_free(_: Box<Store>) {}

#[unsafe(no_mangle)]
extern "C" fn facet_displays_clear(store: &mut Store) { store.clear(); }

/// Takes over what is in a file. Says no if that isn't JSON.
///
/// # Safety
/// `data` must point to `len` bytes.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_displays_load(store: &mut Store, data: *const u8, len: usize, timings: extern "C" fn(i32, i32, u32, bool, &mut Timings), complain: extern "C" fn(*const u8, usize)) -> bool {
    let timings = |width, height, refresh, reduced| {
        let mut all = Timings::default();
        timings(width, height, refresh, reduced, &mut all);
        all
    };
    let outside = Outside { timings: &timings, complain: &|text| complain(text.as_ptr(), text.len()) };
    Store::read(unsafe { slice(data, len) }, &outside).map(|new| *store = new).is_some()
}

#[unsafe(no_mangle)]
extern "C" fn facet_displays_save(store: &Store, context: *mut c_void, write: extern "C" fn(*mut c_void, *const u8, usize)) {
    let text = store.write();
    write(context, text.as_ptr(), text.len());
}

/// What gets remembered from now on may not work. It isn't saved until somebody knows.
#[unsafe(no_mangle)]
extern "C" fn facet_displays_try_out(store: &mut Store) { store.try_out(); }

/// Says whether there is something to save.
#[unsafe(no_mangle)]
extern "C" fn facet_displays_settle(store: &mut Store, has_worked: bool) -> bool { store.settle(has_worked) }

/// # Safety
/// `connected` must point to `len` displays, and everything that they point to must be there.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_displays_query(store: &mut Store, connected: *const Connected, len: usize, is_lid_closed: bool, new_uuid: NewUuid) -> Answer {
    store.query(&unsafe { displays(connected, len) }, is_lid_closed, &uuid(new_uuid))
}

/// Says for each display whether it will be on when the computer starts. Knows nothing about displays that were never together.
///
/// # Safety
/// As for [`facet_displays_query`]. `enabled` needs room for as many answers, which only this function uses.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_displays_expected(store: &Store, connected: *const Connected, len: usize, enabled: *mut bool) -> bool {
    let expected = store.expected(&unsafe { displays(connected, len) }, false);
    expected.map(|all| unsafe { room(enabled, len) }.write_copy_of_slice(&all)).is_some()
}

/// # Safety
/// As for [`facet_displays_query`]. `hints` must have as many.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_displays_invent(store: &mut Store, connected: *const Connected, len: usize, hints: *const Hint, is_lid_closed: bool, has_lid: bool) {
    store.invent(&unsafe { displays(connected, len) }, unsafe { slice(hints, len) }, is_lid_closed, has_lid);
}

/// One of the answers to a question. It stays until the next question.
#[unsafe(no_mangle)]
extern "C" fn facet_displays_wanted(store: &Store, number: usize, wanted: &mut Out<Wanted>) -> bool {
    let Some(Config { display, mode, settings, spot, is_new }) = store.configs().get(number) else { return false };
    let text = |text: Option<&Text>| Many::of(text.map(|t| &t.0[..]));
    wanted.write(Wanted {
        state: State {
            values: settings.values,
            uuid: text(settings.uuid.as_ref()),
            profile: text(settings.profile.as_ref()),
            hdr_profile: text(settings.hdr_profile.as_ref()),
            source: text(Some(&spot.source)),
            custom_modes: Many::of(settings.custom_modes.as_deref()),
            curve: Many::of(settings.curve.as_deref()),
            position: spot.position.into(),
            priority: spot.priority,
            is_enabled: spot.is_enabled,
        },
        mode: *mode,
        display: *display,
        is_new: *is_new,
    });
    true
}

/// # Safety
/// As for [`facet_displays_query`]. `now` must have as many.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_displays_remember(store: &mut Store, connected: *const Connected, now: *const State, len: usize, is_lid_closed: bool, new_uuid: NewUuid) -> bool {
    let state = |s: &State| unsafe {
        let settings = Settings {
            values: s.values,
            uuid: None,
            profile: s.profile.copy().map(Text),
            hdr_profile: s.hdr_profile.copy().map(Text),
            custom_modes: s.custom_modes.copy(),
            curve: s.curve.copy(),
        };
        (settings, Spot { position: s.position.into(), is_enabled: s.is_enabled, priority: s.priority, source: text(&s.source) })
    };
    let now = unsafe { slice(now, len) }.iter().map(state).collect();
    store.remember(&unsafe { displays(connected, len) }, now, is_lid_closed, &uuid(new_uuid))
}

#[unsafe(no_mangle)]
extern "C" fn facet_timings_refresh(timings: &Timings) -> u32 { timings.refresh() }

/// # Safety
/// `points` must point to `len` points.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_curve_sample(points: *const Point, len: usize, light: f64) -> f64 { curve::sample(unsafe { slice(points, len) }, light) }

/// # Safety
/// The names must be there.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_display_has_broken_brightness(manufacturer: *const u8, len: usize, name: *const u8, name_len: usize) -> bool {
    unsafe { quirks::has_broken_brightness(slice(manufacturer, len), slice(name, name_len)) }
}

/// The points from `first` to `last` have to go. Says whether the new one comes to their place.
///
/// # Safety
/// `points` must point to `len` points.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_curve_adjust(points: *const Point, len: usize, new: Point, first: &mut Out<usize>, last: &mut Out<usize>) -> bool {
    let (old, is_needed) = curve::adjust(unsafe { slice(points, len) }, new);
    first.write(old.start);
    last.write(old.end);
    is_needed
}
