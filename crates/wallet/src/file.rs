// SPDX-FileCopyrightText: 2001-2004 George Staikos <staikos@kde.org>
// SPDX-FileCopyrightText: 2013 Alejandro Fiestas Olivares <afiestas@kde.org>
// SPDX-FileCopyrightText: 2013 Valentin Rusu <kde@rusu.info>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! KDE's encrypted files for passwords (`NAME.kwl`). KDE's own programs can read what we write, and the other way round.
//!
//! A file begins with who made it and how, and with hashes of all names, which nobody needs any more. The rest is
//! encrypted: folders with entries, the way a `QDataStream` has them, and in the end a hash that shows whether the
//! password was right.
use blowfish::Blowfish;
use blowfish::cipher::block_padding::NoPadding;
use blowfish::cipher::{BlockDecryptMut, BlockEncryptMut, InnerIvInit, KeyInit};
use md5::{Digest, Md5};
use sha1::compress;
use sha2::Sha512;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::{fmt, io, thread};
use zeroize::Zeroizing;

const MAGIC: &[u8] = b"KWALLET\n\r\0\r\n";
const BLOCK: usize = 8;
const SHA1: usize = 20;
const ROUNDS: u32 = 50_000;
/// Of the key, and of the salt
pub const SIZE: usize = 56;

const OLD_BLOWFISH: u8 = 0;
const GPG: u8 = 2;
const BLOWFISH: u8 = 3;
/// How the key was made: with SHA-1 a long time ago, now with SHA-512
const HASHES: [u8; 2] = [0, 2];
/// More folders than that make no sense.
const FOLDERS: u32 = 0xffff;

/// What an entry is
pub const PASSWORD: i32 = 1;
pub const DATA: i32 = 2;
pub const PAIRS: i32 = 3;

pub type Secret = Zeroizing<Vec<u8>>;

/// The value is as it is in the file. A password is a `QString` there.
#[derive(Clone, PartialEq)]
#[cfg_attr(test, derive(Debug))]
pub struct Entry {
    pub kind: i32,
    pub value: Secret,
}

pub type Folders = BTreeMap<String, BTreeMap<String, Entry>>;

/// Why a file can't be opened. The numbers are KDE's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Problem {
    CantRead = -2,
    NotOurs = -3,
    TooNew = -4,
    /// Usually, that's the wrong password.
    WrongPassword = -9,
    Gpg = -6,
    UnknownCipher = -41,
    Broken = -43,
}

impl Problem {
    /// KDE's text for it. There are translations.
    pub fn text(self) -> &'static str {
        match self {
            Self::CantRead => "Error opening file.",
            Self::NotOurs => "Not a wallet file.",
            Self::TooNew => "Unsupported file format revision.",
            Self::WrongPassword => "Read error - possibly incorrect password.",
            Self::Gpg => "Decryption error.",
            Self::UnknownCipher => "Unknown encryption scheme.",
            Self::Broken => "Corrupt file?",
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(self.text()) }
}

impl std::error::Error for Problem {}

/// What closes a file
#[derive(Clone, PartialEq)]
#[cfg_attr(test, derive(Debug))]
pub enum Lock {
    /// What became of the password and the salt, and that salt. Without it, nobody can open the file any more.
    Key(Secret, Vec<u8>),
    /// The number of a key that `gpg` knows
    Gpg(String),
}

/// What could open one
pub enum Attempt {
    Password(Zeroizing<String>),
    /// The login has it ready, already with the salt.
    Key(Secret),
    Lock(Lock),
}

/// This takes a while, so that nobody can try many passwords.
pub fn key(password: &str, salt: &[u8]) -> Secret {
    let mut key = Zeroizing::new(vec![0; SIZE]);
    pbkdf2::pbkdf2_hmac::<Sha512>(password.as_bytes(), salt, ROUNDS, &mut key);
    key
}

/// Almost SHA-1. KDE's own one takes every four bytes backwards on a PC, in what it reads and in what it says.
/// It's in all files, so it stays.
fn hash(data: &[u8]) -> Zeroizing<[u8; SHA1]> {
    let mut state = Zeroizing::new([0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476, 0xc3d2_e1f0]);
    let mut add = |block: &mut [u8; 64]| {
        block.as_chunks_mut::<4>().0.iter_mut().for_each(|word| word.reverse());
        compress(&mut state, &[(*block).into()]);
    };
    let mut block = Zeroizing::new([0; 64]);
    let (blocks, rest) = data.as_chunks::<64>();
    for all in blocks {
        *block = *all;
        add(&mut block);
    }
    *block = [0; 64];
    block[..rest.len()].copy_from_slice(rest);
    block[rest.len()] = 0x80;
    // The size doesn't fit any more. It would with 55, but not for KDE's.
    if rest.len() >= 55 {
        add(&mut block);
        *block = [0; 64];
    }
    block[56..].copy_from_slice(&(data.len() as u64 * 8).to_be_bytes());
    add(&mut block);
    let mut out = Zeroizing::new([0; SHA1]);
    out.as_chunks_mut::<4>().0.iter_mut().zip(&*state).for_each(|(to, word)| *to = word.to_le_bytes());
    out
}

/// The way of KDE 4, for files that nobody has changed since then
pub fn old_key(password: &str) -> Secret {
    let part = |bytes: &[u8]| {
        // The last one is for the next round and never comes.
        (1..2000).fold(hash(bytes), |all, _| hash(&*all))
    };
    let bytes = password.as_bytes();
    let (first, rest) = bytes.split_at(bytes.len().min(16));
    let mut parts = vec![first];
    if !rest.is_empty() {
        let (second, rest) = rest.split_at(rest.len().min(16));
        parts.push(second);
        if !rest.is_empty() {
            let (third, rest) = rest.split_at(rest.len().min(16));
            parts.push(third);
            // Everything that is left
            parts.extend((!rest.is_empty()).then_some(rest));
        }
    }
    let sizes: &[usize] = match parts.len() {
        1 => &[20],
        2 => &[20, 20],
        3 => &[20, 20, 16],
        _ => &[14; 4],
    };
    let mut key = Zeroizing::new(Vec::with_capacity(SIZE));
    parts.iter().zip(sizes).for_each(|(p, size)| key.extend_from_slice(&part(p)[..*size]));
    key
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (now, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(now)
    }

    fn number(&mut self) -> Option<u32> { Some(u32::from_be_bytes(self.take(4)?.try_into().ok()?)) }

    /// Qt makes a difference between nothing and an empty one. We don't.
    fn bytes(&mut self) -> Option<&'a [u8]> {
        match self.number()? {
            u32::MAX => Some(&[]),
            size => self.take(size as usize),
        }
    }

    fn text(&mut self) -> Option<Zeroizing<String>> { text(self.bytes()?) }
}

fn text(bytes: &[u8]) -> Option<Zeroizing<String>> {
    let (units, []) = bytes.as_chunks::<2>() else { return None };
    let mut out = Zeroizing::new(String::with_capacity(bytes.len() * 3 / 2));
    out.extend(char::decode_utf16(units.iter().map(|b| u16::from_be_bytes(*b))).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)));
    Some(out)
}

fn put_bytes(to: &mut Vec<u8>, bytes: &[u8]) {
    to.extend((bytes.len() as u32).to_be_bytes());
    to.extend(bytes);
}

fn put_text(to: &mut Vec<u8>, text: &str) {
    to.extend((text.encode_utf16().count() as u32 * 2).to_be_bytes());
    to.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
}

/// Without room for more, it would leave copies in memory.
fn text_size(text: &str) -> usize { 4 + text.len() * 2 }

impl Entry {
    pub fn password(text: &str) -> Self {
        let mut value = Zeroizing::new(Vec::with_capacity(text_size(text)));
        put_text(&mut value, text);
        Self { kind: PASSWORD, value }
    }

    pub fn data(bytes: &[u8]) -> Self { Self { kind: DATA, value: Zeroizing::new(bytes.to_vec()) } }

    pub fn pairs(all: &BTreeMap<String, String>) -> Self {
        let mut value = Zeroizing::new(Vec::with_capacity(4 + all.iter().map(|(k, v)| text_size(k) + text_size(v)).sum::<usize>()));
        value.extend((all.len() as u32).to_be_bytes());
        for (key, text) in all {
            put_text(&mut value, key);
            put_text(&mut value, text);
        }
        Self { kind: PAIRS, value }
    }

    /// Nothing if it isn't a password
    pub fn as_password(&self) -> Option<Zeroizing<String>> { (self.kind == PASSWORD).then(|| Reader(&self.value).text())? }

    /// Nothing if it doesn't have pairs
    pub fn as_pairs(&self) -> Option<BTreeMap<String, String>> { (self.kind == PAIRS).then(|| pairs(&self.value))? }
}

/// Texts with names, as a `QDataStream` has them
pub fn pairs(value: &[u8]) -> Option<BTreeMap<String, String>> {
    let mut from = Reader(value);
    let count = from.number()?;
    let all = (0..count).map(|_| Some((from.text()?.to_string(), from.text()?.to_string()))).collect::<Option<_>>()?;
    from.0.is_empty().then_some(all)
}

fn unpack(all: &[u8]) -> Option<Folders> {
    let mut from = Reader(all);
    let mut folders = Folders::new();
    while !from.0.is_empty() {
        let name = from.text()?.to_string();
        let count = from.number()?;
        let folder = folders.entry(name).or_default();
        for _ in 0..count {
            let name = from.text()?.to_string();
            let kind = from.number()? as i32;
            folder.insert(name, Entry { kind, value: Zeroizing::new(from.bytes()?.to_vec()) });
        }
    }
    Some(folders)
}

/// The hashes of all names, and everything
fn pack(folders: &Folders) -> (Vec<u8>, Secret) {
    let size = folders.iter().map(|(name, all)| 4 + text_size(name) + all.iter().map(|(key, e)| 8 + text_size(key) + e.value.len()).sum::<usize>()).sum();
    let (mut names, mut all) = ((folders.len() as u32).to_be_bytes().to_vec(), Zeroizing::new(Vec::with_capacity(size)));
    for (name, entries) in folders {
        let count = (entries.len() as u32).to_be_bytes();
        names.extend(Md5::digest(name));
        names.extend(count);
        put_text(&mut all, name);
        all.extend(count);
        for (key, entry) in entries {
            names.extend(Md5::digest(key));
            put_text(&mut all, key);
            all.extend(entry.kind.to_be_bytes());
            put_bytes(&mut all, &entry.value);
        }
    }
    (names, all)
}

fn encrypt(all: &[u8], key: &[u8]) -> Result<Vec<u8>, Problem> {
    let size = BLOCK + 4 + all.len() + SHA1;
    // Always at least one byte, like KDE's.
    let fill = BLOCK - size % BLOCK;
    let mut random = [0; 2 * BLOCK];
    getrandom::fill(&mut random).map_err(|_| Problem::CantRead)?;
    let mut out = Zeroizing::new(Vec::with_capacity(size + fill));
    out.extend(&random[..BLOCK]);
    put_bytes(&mut out, all);
    out.extend(&random[BLOCK..][..fill]);
    out.extend(&*hash(all));
    let cipher: Blowfish = Blowfish::new_from_slice(key).map_err(|_| Problem::UnknownCipher)?;
    Ok(cbc::Encryptor::inner_iv_init(cipher, &[0; BLOCK].into()).encrypt_padded_vec_mut::<NoPadding>(&out))
}

fn decrypt(all: &[u8], key: &[u8], is_old: bool) -> Result<Secret, Problem> {
    const WRONG: Problem = Problem::WrongPassword;
    if all.len() < BLOCK + 4 + SHA1 || !all.len().is_multiple_of(BLOCK) {
        return Err(Problem::Broken);
    }
    let cipher: Blowfish = Blowfish::new_from_slice(key).map_err(|_| Problem::UnknownCipher)?;
    let mut plain = Zeroizing::new(all.to_vec());
    let done = if is_old {
        cipher.decrypt_padded_mut::<NoPadding>(&mut plain).is_ok()
    } else {
        cbc::Decryptor::inner_iv_init(cipher, &[0; BLOCK].into()).decrypt_padded_mut::<NoPadding>(&mut plain).is_ok()
    };
    if !done {
        return Err(Problem::Broken);
    }
    let (rest, sum) = plain.split_at(all.len() - SHA1);
    let inside = Reader(&rest[BLOCK..]).bytes().ok_or(WRONG)?;
    if hash(inside)[..] != *sum {
        return Err(WRONG);
    }
    Ok(Zeroizing::new(inside.to_vec()))
}

/// `gpg` asks for the password itself, if it has to.
fn gpg(arguments: &[&str], input: &[u8]) -> io::Result<Secret> {
    let mut child = Command::new("gpg").args(["--batch", "--quiet", "--no-tty"]).args(arguments).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let mut to = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
    let mut out = Zeroizing::new(Vec::new());
    let written = thread::scope(|s| {
        let writer = s.spawn(move || to.write_all(input));
        let read = child.stdout.take().map_or(Ok(0), |mut from| from.read_to_end(&mut out));
        writer.join().unwrap_or_else(|_| Err(io::ErrorKind::BrokenPipe.into())).and(read)
    });
    // It could be happy with half of it.
    let is_done = child.wait()?.success() && written? > 0;
    if is_done { Ok(out) } else { Err(io::Error::other("gpg failed")) }
}

fn from_gpg(all: &[u8]) -> Result<(Folders, Lock), Problem> {
    let plain = gpg(&["--decrypt"], all).map_err(|_| Problem::Gpg)?;
    let mut from = Reader(&plain);
    let mut read = || {
        let key = from.text()?.to_string();
        // The hashes of all names
        from.bytes()?;
        Some((unpack(from.bytes()?)?, Lock::Gpg(key)))
    };
    read().ok_or(Problem::Broken)
}

/// What is in a file, what closes it, and whether it's in an old format
pub fn open(file: &[u8], salt: &[u8], with: &Attempt) -> Result<(Folders, Lock, bool), Problem> {
    let mut from = Reader(file);
    if from.take(MAGIC.len()) != Some(MAGIC) {
        return Err(Problem::NotOurs);
    }
    let Some(&[0, version @ (0 | 1), cipher, hash]) = from.take(4) else { return Err(Problem::TooNew) };
    match cipher {
        // The key of the login is for other wallets, and there's no desktop yet that could ask for the right one.
        GPG if hash != 0 => return Err(Problem::UnknownCipher),
        GPG if matches!(with, Attempt::Key(_)) => return Err(Problem::WrongPassword),
        GPG => return from_gpg(from.0).map(|(folders, lock)| (folders, lock, false)),
        OLD_BLOWFISH | BLOWFISH if HASHES.contains(&hash) => {}
        _ => return Err(Problem::UnknownCipher),
    }
    let mut names = || {
        let count = from.number().filter(|n| *n <= FOLDERS)?;
        for _ in 0..count {
            from.take(16)?;
            let entries = from.number()? as usize;
            from.take(entries.checked_mul(16)?)?;
        }
        Some(())
    };
    names().ok_or(Problem::Broken)?;
    let mut salt = salt;
    let mut key = match with {
        Attempt::Password(password) if version == 0 => old_key(password),
        // Without the salt, nobody can open it.
        Attempt::Password(_) if salt.is_empty() => return Err(Problem::Broken),
        Attempt::Password(password) => key(password, salt),
        Attempt::Key(key) => key.clone(),
        Attempt::Lock(Lock::Key(key, own)) => {
            salt = own;
            key.clone()
        }
        Attempt::Lock(Lock::Gpg(_)) => return Err(Problem::WrongPassword),
    };
    let inside = decrypt(from.0, &key, cipher == OLD_BLOWFISH)?;
    // The password was right, so whatever is odd here is really broken. Nobody should write over it.
    let folders = unpack(&inside).ok_or(Problem::Broken)?;
    if version == 0 && let Attempt::Password(password) = with && !salt.is_empty() {
        key = self::key(password, salt);
    }
    Ok((folders, Lock::Key(key, salt.to_vec()), version == 0 || cipher == OLD_BLOWFISH))
}

/// The whole file
pub fn close(folders: &Folders, lock: &Lock) -> Result<Vec<u8>, Problem> {
    let (names, all) = pack(folders);
    let mut out = MAGIC.to_vec();
    match lock {
        Lock::Key(key, _) => {
            // The last one says that the key was made with SHA-512.
            out.extend([0, 1, BLOWFISH, 2]);
            out.extend(names);
            out.extend(encrypt(&all, key)?);
        }
        Lock::Gpg(key) => {
            out.extend([0, 1, GPG, 0]);
            let mut inside = Zeroizing::new(Vec::with_capacity(text_size(key) + names.len() + all.len() + 8));
            put_text(&mut inside, key);
            put_bytes(&mut inside, &names);
            put_bytes(&mut inside, &all);
            // It was good enough for this wallet when somebody chose it.
            out.extend(&*gpg(&["--trust-model", "always", "--encrypt", "--recipient", key], &inside).map_err(|_| Problem::Gpg)?);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    // From KDE's own code
    const OLD: &[(&str, &str)] = &[
        ("", "e6a93e8bb9bb9cc588750a88a862a701382fbb58"),
        ("pass", "63d8ee7c11585d9f40a8aa06cb00322c1598fb75"),
        ("0123456789abcdef", "62db592469380db95b6470ab7d28b6ad860d0d6e"),
        ("0123456789abcdefg", "62db592469380db95b6470ab7d28b6ad860d0d6e046fd681fa5e6dbd80a8f87a8a8e75fab5731171"),
        ("0123456789abcdef0123456789abcdef0123456789abcdef", "62db592469380db95b6470ab7d28b6ad860d0d6e62db592469380db95b6470ab7d28b6ad860d0d6e62db592469380db95b6470ab7d28b6ad"),
        ("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", "62db592469380db95b6470ab7d2862db592469380db95b6470ab7d2862db592469380db95b6470ab7d283021f4c55fd0283e2dd0ba506710"),
    ];

    fn password(text: &str) -> Attempt { Attempt::Password(Zeroizing::new(text.into())) }

    fn example() -> Folders {
        let pairs = Entry::pairs(&BTreeMap::from([("login".into(), "ada".into()), ("password".into(), "🦀 ä".into())]));
        let first = BTreeMap::from([("mail".into(), Entry::password("s3cret")), ("empty".into(), Entry::password("")), ("web".into(), pairs)]);
        Folders::from([("Passwords".into(), first), ("Größe/x".into(), [("raw".into(), Entry::data(b"\0\xff"))].into()), ("none".into(), BTreeMap::new())])
    }

    #[test]
    fn there_and_back() {
        let key = key("pass", b"salt");
        let lock = Lock::Key(key.clone(), b"salt".to_vec());
        for count in 0..20 {
            let mut folders = example();
            folders.insert("size".into(), [("x".into(), Entry::data(&vec![7; count]))].into());
            let file = close(&folders, &lock).unwrap();
            assert_eq!(open(&file, b"salt", &Attempt::Key(key.clone())).unwrap(), (folders.clone(), lock.clone(), false));
            assert_eq!(open(&file, b"another", &Attempt::Lock(lock.clone())).unwrap(), (folders, lock.clone(), false));
        }
        let file = close(&example(), &lock).unwrap();
        assert_eq!(open(&file, b"salt", &password("pass")).unwrap(), (example(), lock, false));
        assert_eq!(open(&file, b"salt", &password("Pass")).unwrap_err(), Problem::WrongPassword);
        assert_eq!(open(&file, b"", &password("pass")).unwrap_err(), Problem::Broken);
        let entry = &example()["Passwords"]["web"];
        assert_eq!((entry.as_pairs().unwrap().len(), entry.as_password()), (2, None));
        assert_eq!(*Entry::password("ä🦀").as_password().unwrap(), "ä🦀");
        assert_eq!((pairs(&[0, 0, 0, 1]), pairs(&[0, 0, 0, 0, 0]), pairs(&[0; 4])), (None, None, Some(BTreeMap::new())));
        let mut other = file;
        for hash in 0..=255 {
            other[MAGIC.len() + 3] = hash;
            assert_eq!(open(&other, b"salt", &password("pass")).is_ok(), HASHES.contains(&hash));
        }
    }

    #[test]
    fn empty() {
        let file = close(&Folders::new(), &Lock::Key(key("", b"salt"), Vec::new())).unwrap();
        assert!(open(&file, b"salt", &password("")).unwrap().0.is_empty());
    }

    /// No matter what is wrong with a file: nobody gets something else than what was in there.
    #[test]
    fn damaged() {
        let lock = Lock::Key(key("pass", b"salt"), b"salt".to_vec());
        let file = close(&example(), &lock).unwrap();
        let with = Attempt::Lock(lock);
        // How the key was made, and the hashes of names
        let nobody_cares = MAGIC.len() + 1..MAGIC.len() + 4 + pack(&example()).0.len();
        for at in 0..file.len() {
            for bit in 0..8 {
                let mut other = file.clone();
                other[at] ^= 1 << bit;
                if let Ok((folders, ..)) = open(&other, b"salt", &with) {
                    // The first block is random, but it changes the next one, too.
                    assert!(folders == example() && nobody_cares.contains(&at), "byte {at}, bit {bit}");
                }
            }
            assert!(open(&file[..at], b"salt", &with).is_err());
        }
    }

    /// Made with Python: 2000 times SHA-1 for every 16 bytes
    fn hex(bytes: &[u8]) -> String { bytes.iter().map(|b| format!("{b:02x}")).collect() }

    #[test]
    fn hashes() {
        // Everything from KDE's own code; the last one is the hash of all hashes up to 300 bytes.
        let all: Vec<u8> = (0..300_u32).map(|i| (i * 7 + 1) as u8).collect();
        let together: Vec<u8> = (0..=300).flat_map(|n| *hash(&all[..n])).collect();
        for (data, sum) in [
            (&b""[..], "1ef84498ecf608147d1332b9cfd7be33a318f5dc"),
            (b"abc", "9006c21416fb53f6804f6e39b4af9d4c4f3d516e"),
            (&all[..55], "eeaab41233042e0a4c6b38b9a5fcde431db288e4"),
            (&all[..64], "7e5856a2b7305513a0cef50b3b2d3df39154f3ab"),
            (&all, "f39867a6e889bca1c863d25473c55f71b24692ec"),
            (&together, "b23e72593337a45877027040980269d29fbcac3d"),
        ] {
            assert_eq!(hex(&*hash(data)), sum);
        }
    }

    #[test]
    fn from_kde() {
        // Written by KDE's program
        let (file, salt) = (include_bytes!("../tests/data/kdewallet.kwl"), include_bytes!("../tests/data/kdewallet.salt"));
        let (folders, _, is_old) = open(file, salt, &password("päss_word")).unwrap();
        assert!(!is_old);
        assert_eq!(folders.keys().collect::<Vec<_>>(), ["Form Data", "Passwords", "ä"]);
        assert_eq!(folders["Passwords"]["mail"].kind, 1);
        assert_eq!(hex(&folders["Passwords"]["mail"].value), "0000001000670065006800650069006d002000f6");
        // Bytes are text in there: "AQL/".
        assert_eq!(hex(&folders["ä"]["b/bytes"].value), "0000000800410051004c002f");
        assert_eq!(open(file, salt, &password("wrong")).err(), Some(Problem::WrongPassword));
    }

    #[test]
    fn old_keys() {
        for (password, all) in OLD {
            assert_eq!(hex(&old_key(password)), *all, "{password}");
        }
    }
}
