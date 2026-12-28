// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the system knows about a user
use std::ffi::{CStr, CString, OsStr};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::ptr;

/// Those that systemd-homed gives to people
const HOMED: RangeInclusive<u32> = 60001..=60513;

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
        // Safety: see `look_up`.
        let found = Self::look_up(|entry, room, size, found| unsafe { libc::getpwnam_r(wanted.as_ptr(), entry, room, size, found) })?;
        found.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("there is no user {name}")))
    }

    pub fn with_number(user: u32) -> io::Result<Self> {
        // Safety: see `look_up`.
        let found = Self::look_up(|entry, room, size, found| unsafe { libc::getpwuid_r(user, entry, room, size, found) })?;
        found.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("there is no user with the number {user}")))
    }

    fn look_up(ask: impl Fn(*mut libc::passwd, *mut libc::c_char, usize, *mut *mut libc::passwd) -> libc::c_int) -> io::Result<Option<Self>> {
        let mut room = vec![0; 1 << 10];
        loop {
            // Safety: plain numbers and pointers. The texts are in `room`, and are copied before it goes.
            let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
            let mut found = ptr::null_mut();
            let error = ask(&mut entry, room.as_mut_ptr(), room.len(), &mut found);
            if error == libc::ERANGE && room.len() < 1 << 20 {
                room.resize(room.len() * 4, 0);
                continue;
            }
            if error != 0 {
                return Err(io::Error::from_raw_os_error(error));
            }
            return Ok((!found.is_null()).then(|| unsafe { read(&entry) }));
        }
    }

    /// Which numbers are people, in the system's settings for new users
    pub fn numbers(text: &str) -> (u32, u32) {
        let find = |key: &str| text.lines().find_map(|l| l.split('#').next()?.trim().strip_prefix(key)?.trim().parse().ok());
        (find("UID_MIN ").or_else(|| find("UID_MIN\t")).unwrap_or(1000), find("UID_MAX ").or_else(|| find("UID_MAX\t")).unwrap_or(60000))
    }

    /// Whether the login screen offers this one
    pub fn can_log_in(&self, (first, last): (u32, u32)) -> bool {
        let is_closed = ["nologin", "false"].iter().any(|s| self.shell.file_name().is_some_and(|f| f == *s));
        !is_closed && ((first..=last).contains(&self.user) || HOMED.contains(&self.user))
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
        assert_eq!(Person::with_number(0).unwrap().name, "root");
        assert_eq!(Person::with_number(u32::MAX - 7).unwrap_err().kind(), io::ErrorKind::NotFound);
        assert!(root.needs_password && Person::all().iter().any(|p| p.name == "root" && p.home == root.home));
    }

    #[test]
    fn people() {
        let range = Person::numbers("# UID_MIN 5\nUID_MIN\t\t 1000\nUID_MAX  60000 # many\nSYS_UID_MIN 500\n");
        assert_eq!((range, Person::numbers("")), ((1000, 60000), (1000, 60000)));
        let person = |user, shell: &str| Person { name: "x".into(), user, group: 1, home: "/".into(), shell: shell.into(), title: String::new(), needs_password: true };
        let can = |user, shell| person(user, shell).can_log_in(range);
        assert!(can(1000, "/bin/zsh") && can(60000, "") && can(60100, "/bin/sh"));
        assert!(!can(0, "/bin/bash") && !can(1000, "/usr/bin/nologin") && !can(1001, "/bin/false") && !can(65534, "/bin/sh"));
    }
}
