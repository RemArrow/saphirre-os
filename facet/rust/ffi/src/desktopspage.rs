// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::text::Utf16;
use crate::{Out, slice};
use facet_pages::desktops::{Call, Desktops, News, Part};

/// An id or a name with what belongs to it. Both stay until the desktops change.
#[repr(C)]
pub struct Named {
    id: Utf16,
    name: Utf16,
}

#[repr(C)]
pub struct Told {
    kind: i32,
    /// A [`Part`] or a [`Call`], or whether something failed while it was saved
    what: i32,
    /// -1 for all
    place: isize,
}

impl From<News> for Told {
    fn from(news: News) -> Told {
        let told = |kind, what, place: Option<usize>| Told { kind, what, place: place.map_or(-1, |place| place as isize) };
        match news {
            News::ResetBegins => told(0, 0, None),
            News::ResetEnds => told(1, 0, None),
            News::Added(place) => told(2, 0, Some(place)),
            News::Removed(place) => told(3, 0, Some(place)),
            News::Changed(part) => told(4, part as i32, None),
            News::ChangedAt(part, place) => told(4, part as i32, Some(place)),
            News::Rows => told(5, 0, None),
            News::Count => told(6, 0, None),
            News::Ready => told(7, 0, None),
            News::UserModified => told(8, 0, None),
            News::ServerModified => told(9, 0, None),
            News::Failed(saving) => told(10, saving.into(), None),
            News::Call(call, number) => told(11, call as i32, Some(number)),
        }
    }
}

const _: () = assert!(Part::Row as i32 == 2 && Call::Rows as i32 == 3); // as in desktopspage.h

#[unsafe(no_mangle)]
extern "C" fn facet_desktopspage_new() -> Box<Desktops> { Box::default() }

#[unsafe(no_mangle)]
extern "C" fn facet_desktopspage_free(_desktops: Option<Box<Desktops>>) {}

/// Says if there was something.
#[unsafe(no_mangle)]
extern "C" fn facet_desktopspage_next(desktops: &mut Desktops, to: &mut Out<Told>) -> bool { desktops.news().map(|news| to.write(news.into())).is_some() }

#[unsafe(no_mangle)]
extern "C" fn facet_desktopspage_len(desktops: &Desktops) -> usize { desktops.len() }

#[unsafe(no_mangle)]
extern "C" fn facet_desktopspage_get(desktops: &Desktops, place: usize) -> Named { Named { id: desktops.id(place).into(), name: desktops.name(place).into() } }

#[unsafe(no_mangle)]
extern "C" fn facet_desktopspage_named(desktops: &Desktops, number: usize) -> Named {
    let (id, name) = desktops.named(number);
    Named { id: id.into(), name: name.into() }
}

#[unsafe(no_mangle)]
extern "C" fn facet_desktopspage_server(desktops: &Desktops, place: usize) -> Utf16 { desktops.server_id(place).into() }

/// # Safety
/// See [`Utf16::letters`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_desktopspage_has_name(desktops: &Desktops, name: Utf16) -> bool { desktops.has_name(unsafe { name.letters() }) }

#[unsafe(no_mangle)]
extern "C" fn facet_desktopspage_rows(desktops: &Desktops) -> i32 { desktops.rows() }

#[unsafe(no_mangle)]
extern "C" fn facet_desktopspage_row(desktops: &Desktops, place: usize) -> i32 { desktops.row(place) }

#[unsafe(no_mangle)]
extern "C" fn facet_desktopspage_user_modified(desktops: &Desktops) -> bool { desktops.user_modified() }

#[unsafe(no_mangle)]
extern "C" fn facet_desktopspage_server_modified(desktops: &Desktops) -> bool { desktops.server_modified() }

#[unsafe(no_mangle)]
extern "C" fn facet_desktopspage_is_default(desktops: &Desktops) -> bool { desktops.is_default() }

#[unsafe(no_mangle)]
extern "C" fn facet_desktopspage_set_rows(desktops: &mut Desktops, rows: i32) { desktops.set_rows(rows); }

/// # Safety
/// See [`Utf16::letters`]. The texts must not be ones of the desktops, here and below.
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_desktopspage_create(desktops: &mut Desktops, id: Utf16, name: Utf16) { unsafe { desktops.create(id.letters(), name.letters()) } }

/// # Safety
/// See [`facet_desktopspage_create`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_desktopspage_remove(desktops: &mut Desktops, id: Utf16) { desktops.remove(unsafe { id.letters() }) }

/// # Safety
/// See [`facet_desktopspage_create`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_desktopspage_rename(desktops: &mut Desktops, id: Utf16, name: Utf16) { unsafe { desktops.rename(id.letters(), name.letters()) } }

#[unsafe(no_mangle)]
extern "C" fn facet_desktopspage_defaults(desktops: &mut Desktops) { desktops.defaults(); }

#[unsafe(no_mangle)]
extern "C" fn facet_desktopspage_load(desktops: &mut Desktops) { desktops.load(); }

#[unsafe(no_mangle)]
extern "C" fn facet_desktopspage_sync(desktops: &mut Desktops) { desktops.sync(); }

/// # Safety
/// `all` must point to `len` of them, and see [`facet_desktopspage_create`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_desktopspage_answer(desktops: &mut Desktops, all: *const Named, len: usize, rows: i32) {
    desktops.answer(unsafe { slice(all, len) }.iter().map(|one| unsafe { (one.id.letters().to_vec(), one.name.letters().to_vec()) }), rows);
}

/// # Safety
/// See [`facet_desktopspage_create`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_desktopspage_created(desktops: &mut Desktops, id: Utf16, known: Utf16, name: Utf16, place: u32) {
    unsafe { desktops.created(id.letters(), known.letters(), name.letters(), place as usize) }
}

/// # Safety
/// See [`facet_desktopspage_create`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_desktopspage_removed(desktops: &mut Desktops, id: Utf16) { desktops.removed(unsafe { id.letters() }) }

/// # Safety
/// See [`facet_desktopspage_create`].
#[unsafe(no_mangle)]
unsafe extern "C" fn facet_desktopspage_renamed(desktops: &mut Desktops, id: Utf16, name: Utf16) { unsafe { desktops.renamed(id.letters(), name.letters()) } }

#[unsafe(no_mangle)]
extern "C" fn facet_desktopspage_rows_changed(desktops: &mut Desktops, rows: i32) { desktops.rows_changed(rows); }

#[unsafe(no_mangle)]
extern "C" fn facet_desktopspage_answered(desktops: &mut Desktops, failed: bool) { desktops.answered(failed); }

#[unsafe(no_mangle)]
extern "C" fn facet_desktopspage_failed(desktops: &mut Desktops) { desktops.failed(); }
