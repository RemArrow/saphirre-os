// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The places at the side of file windows. They are in a file of bookmarks.
use anyhow::{Context, Result};
use jiff::Timestamp;
use saphirre_kde::config::{replace, soon};
use saphirre_kde::text::html;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

/// KDE puts in the usual places when it sees that they are missing.
const EMPTY: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE xbel>\n<xbel xmlns:bookmark=\"http://www.freedesktop.org/standards/desktop-bookmarks\" xmlns:kdepriv=\"http://www.kde.org/kdepriv\" xmlns:mime=\"http://www.freedesktop.org/standards/shared-mime-info\">\n</xbel>\n";
const END: &str = "</xbel>";

fn file() -> PathBuf { saphirre_kde::mime::data_folders().swap_remove(0).join("user-places.xbel") }

/// Where the first bookmark with such an address is in the file, with the space in front of it
fn find(all: &str, which: impl Fn(&str) -> bool) -> Option<(usize, usize)> {
    const START: &str = "<bookmark href=\"";
    let (start, _) = all.match_indices(START).find(|(at, _)| all[at + START.len()..].split_once('"').is_some_and(|(address, _)| which(address)))?;
    let end = start + all[start..].find("</bookmark>")? + "</bookmark>".len();
    Some((all[..start].trim_end().len(), end))
}

/// A phone itself, and not a folder on it: only that is ours.
fn is_phone(address: &str) -> bool { address.strip_prefix("obexftp://").is_some_and(|a| !a.trim_end_matches('/').contains('/')) }

fn added(all: &str, name: &str, address: &str, icon: &str, id: &str) -> Option<String> {
    let place = html(address);
    if find(all, |a| a == place).is_some() {
        return None;
    }
    let end = all.rfind(END)?;
    let new = format!(
        " <bookmark href=\"{}\">\n  <title>{}</title>\n  <info>\n   <metadata owner=\"http://freedesktop.org\">\n    <bookmark:icon name=\"{}\"/>\n   </metadata>\n   <metadata owner=\"http://www.kde.org\">\n    <ID>{id}</ID>\n   </metadata>\n  </info>\n </bookmark>\n",
        html(address), html(name), html(icon)
    );
    Some(format!("{}\n{new}{END}\n", all[..end].trim_end()))
}

fn without(all: &str, which: impl Fn(&str) -> bool) -> Option<String> {
    let mut left = all.to_owned();
    while let Some((from, to)) = find(&left, &which) {
        left.replace_range(from..to, "");
    }
    (left != all).then_some(left)
}

/// One change after the other, while everything else goes on. The end of the program waits for them.
fn later(work: impl FnOnce() -> Result<()> + Send + 'static) { drop(soon(|| work().context("the places"))); }

/// Does nothing if it is there already.
pub fn add(name: String, address: String, icon: String) { later(move || add_now(&name, &address, &icon)); }

fn add_now(name: &str, address: &str, icon: &str) -> Result<()> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let id = format!("{}/{}", Timestamp::now().as_second(), NEXT.fetch_add(1, Ordering::Relaxed));
    let all = match fs::read_to_string(file()) {
        Err(e) if e.kind() == ErrorKind::NotFound => EMPTY.into(),
        // What is there must not get lost only because nobody can read it.
        all => all?,
    };
    added(&all, name, address, icon, &id).map_or(Ok(()), |new| replace(&file(), new.as_bytes()))
}

fn remove(which: impl Fn(&str) -> bool) -> Result<()> {
    let Ok(all) = fs::read_to_string(file()) else { return Ok(()) };
    without(&all, which).map_or(Ok(()), |new| replace(&file(), new.as_bytes()))
}

/// Folders inside of it that the user has put there stay.
pub fn remove_one(address: &str) {
    let address = html(address);
    later(move || remove(|a| a == address));
}

/// Of these, too
pub fn remove_phones() { later(|| remove(is_phone)); }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_gone() {
        let first = added(EMPTY, "A & <B>", "obexftp://aa-bb", "smartphone", "1/0").unwrap();
        assert!(first.contains("<title>A &amp; &lt;B&gt;</title>") && first.ends_with(" </bookmark>\n</xbel>\n"));
        assert_eq!(added(&first, "again", "obexftp://aa-bb", "", ""), None);
        let both = added(&first, "C", "obexftp://cc", "phone", "1/1").unwrap();
        assert_eq!(without(&both, |a| a == "obexftp://cc").unwrap(), first);
        assert_eq!(without(&both, is_phone).unwrap(), EMPTY);
        assert_eq!(without(EMPTY, is_phone), None);
        assert_eq!(added("broken", "", "", "", ""), None);
        // A folder in there is another place.
        let folder = added(EMPTY, "Pictures", "obexftp://aa-bb/DCIM", "folder", "1/2").unwrap();
        let both = added(&folder, "A", "obexftp://aa-bb", "phone", "1/3").unwrap();
        assert_eq!(without(&both, is_phone).unwrap(), folder);
        assert_eq!(without(&folder, is_phone), None);
    }
}
