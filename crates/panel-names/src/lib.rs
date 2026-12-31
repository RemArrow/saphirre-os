// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Comes into plasmashell before Qt (`LD_PRELOAD`). When plasmashell wants the names of the servers for notifications and
//! jobs, it gets others, and `saphirre-notices` can have the real ones. It finds the panel by the others. Everything else
//! in plasmashell stays as it is, and believes that it has got what it wanted.
#![cfg(target_arch = "x86_64")]
use std::env;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr;
use std::slice;

const FILE: &str = "libsaphirre_panel_names.so";
/// `QDBusConnectionInterface::registerService(const QString &, ServiceQueueOptions, ServiceReplacementOptions)`
const METHOD: &CStr = c"_ZN24QDBusConnectionInterface15registerServiceERK7QStringNS_19ServiceQueueOptionsENS_25ServiceReplacementOptionsE";
const NEXT: *mut c_void = -1isize as *mut c_void;

/// How Qt 6 keeps a text. Without `owner`, it belongs to nobody and stays for good.
#[repr(C)]
pub struct Text {
    owner: *mut c_void,
    letters: *const u16,
    len: isize,
}

type Register = unsafe extern "C" fn(*mut c_void, *mut c_void, *const Text, c_int, c_int) -> *mut c_void;

unsafe extern "C" {
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
}

const fn wide<const N: usize>(text: &str) -> [u16; N] {
    let mut out = [0; N];
    let mut i = 0;
    while i + 1 < N {
        out[i] = text.as_bytes()[i] as u16;
        i += 1;
    }
    out
}

macro_rules! names {
    ($($old:literal => $new:literal),*) => { [$(($old, { static NEW: [u16; $new.len() + 1] = wide($new); &NEW })),*] };
}

fn other(name: &[u16]) -> Option<&'static [u16]> {
    let all: [(&str, &'static [u16]); 3] = names![
        "org.freedesktop.Notifications" => "org.saphirre.panel.Notifications",
        "org.kde.JobViewServer" => "org.saphirre.panel.JobViewServer",
        "org.kde.kuiserver" => "org.saphirre.panel.kuiserver"
    ];
    all.into_iter().find(|(old, _)| old.encode_utf16().eq(name.iter().copied())).map(|(_, new)| new)
}

/// In place of Qt's. The first argument is where the answer goes.
///
/// # Safety
/// Only Qt's own callers know this name, and they give it what Qt wants.
#[unsafe(export_name = "_ZN24QDBusConnectionInterface15registerServiceERK7QStringNS_19ServiceQueueOptionsENS_25ServiceReplacementOptionsE")]
pub unsafe extern "C" fn register(answer: *mut c_void, this: *mut c_void, name: *const Text, queue: c_int, replace: c_int) -> *mut c_void {
    // SAFETY: Qt's own method has the same arguments, and its library is there, because only it calls us.
    unsafe {
        let next = dlsym(NEXT, METHOD.as_ptr());
        if next.is_null() {
            eprintln!("{FILE}: Qt has no such method any more");
            std::process::abort();
        }
        let next: Register = std::mem::transmute(next);
        let given = (!name.is_null() && !(*name).letters.is_null()).then(|| slice::from_raw_parts((*name).letters, (*name).len.max(0) as usize));
        match given.and_then(other) {
            // Without the 0 at the end
            Some(new) => next(answer, this, &Text { owner: ptr::null_mut(), letters: new.as_ptr(), len: new.len() as isize - 1 }, queue, replace),
            None => next(answer, this, name, queue, replace),
        }
    }
}

/// Programs that plasmashell starts don't need this.
extern "C" fn leave() {
    const KEY: &str = "LD_PRELOAD";
    let Ok(all) = env::var(KEY) else { return };
    let rest: Vec<_> = all.split([':', ' ']).filter(|f| !f.is_empty() && !f.ends_with(FILE)).collect();
    // SAFETY: The program hasn't begun yet, so it has no other threads.
    unsafe { if rest.is_empty() { env::remove_var(KEY) } else { env::set_var(KEY, rest.join(":")) } }
}

#[used]
#[unsafe(link_section = ".init_array")]
static START: extern "C" fn() = leave;
