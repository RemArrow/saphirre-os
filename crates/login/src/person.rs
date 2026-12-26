// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the system knows about a user
use std::ffi::{CStr, CString, OsStr};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr;

#[derive(Debug)]
pub struct Person {
    pub name: String,
    pub user: u32,
    pub group: u32,
    pub home: PathBuf,
    pub shell: PathBuf,
    /// The name for other people, if there is one
    pub title: String,
    pub needs_password: bool,
}

/// Safety: the texts have to be there while this runs.
unsafe fn read(entry: &libc::passwd) -> Person {
    let text = |text: *const libc::c_char| if text.is_null() { &[][..] } else { unsafe { CStr::from_ptr(text) }.to_bytes() };
    let path = |file| PathBuf::from(OsStr::from_bytes(text(file)));
    let name = String::from_utf8_lossy(text(entry.pw_name)).into_owned();
    // After a comma, there can be a telephone number. An old custom is to write "&" for the name.
    let title = String::from_utf8_lossy(text(entry.pw_gecos)).split(',').next().unwrap_or_default().replace('&', &name).trim().to_owned();
    Person { name, user: entry.pw_uid, group: entry.pw_gid, home: path(entry.pw_dir), shell: path(entry.pw_shell), title, needs_password: !text(entry.pw_passwd).is_empty() }
}

impl Person {
    /// Everybody whom the system knows. This must not run twice at the same time.
    pub fn all() -> Vec<Self> {
        let mut all = Vec::new();
        // Safety: the texts stay until the next call.
        unsafe {
            libc::setpwent();
            while let Some(entry) = libc::getpwent().as_ref() {
                all.push(read(entry));
            }
            libc::endpwent();
        }
        all
    }

    pub fn find(name: &str) -> io::Result<Self> {
        let wanted = CString::new(name)?;
        let mut room = vec![0; 1 << 10];
        loop {
            // Safety: plain numbers and pointers. The texts are in `room`, and are copied before it goes.
            let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
            let mut found = ptr::null_mut();
            let error = unsafe { libc::getpwnam_r(wanted.as_ptr(), &mut entry, room.as_mut_ptr(), room.len(), &mut found) };
            if error == libc::ERANGE && room.len() < 1 << 20 {
                room.resize(room.len() * 4, 0);
                continue;
            }
            if error != 0 {
                return Err(io::Error::from_raw_os_error(error));
            }
            if found.is_null() {
                return Err(io::Error::new(io::ErrorKind::NotFound, format!("there is no user {name}")));
            }
            return Ok(unsafe { read(&entry) });
        }
    }

    pub fn groups(&self) -> io::Result<Vec<u32>> {
        let name = CString::new(&*self.name)?;
        let mut all = vec![0; 32];
        loop {
            let mut count = all.len() as libc::c_int;
            // Safety: `count` says how much room there is.
            let result = unsafe { libc::getgrouplist(name.as_ptr(), self.group, all.as_mut_ptr(), &mut count) };
            if result >= 0 {
                all.truncate(count as usize);
                return Ok(all);
            }
            // The kernel knows no more groups than this for one program.
            if all.len() >= 1 << 16 {
                return Err(io::Error::other("too many groups"));
            }
            all.resize((count as usize).max(all.len() * 2), 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_is_always_there() {
        let root = Person::find("root").unwrap();
        assert_eq!((root.user, root.group, &*root.name), (0, 0, "root"));
        assert!(root.home.is_absolute() && root.groups().unwrap().contains(&0));
        assert_eq!(Person::find("nobody-has-this-name").unwrap_err().kind(), io::ErrorKind::NotFound);
        assert!(Person::find("a\0b").is_err());
        assert!(root.needs_password && Person::all().iter().any(|p| p.name == "root" && p.home == root.home));
    }
}
