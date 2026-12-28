// SPDX-FileCopyrightText: 2015-2016 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The file that the index is in: twelve tables, kept by LMDB. Dolphin, the launcher and KDE's program that reads
//! documents have it open at the same time as we do, so it has to be the same LMDB as theirs: the one of the system.
use anyhow::{Context, Result, bail, ensure};
use rustix::fs::{IFlags, Mode, OFlags, fstat, ioctl_getflags, ioctl_setflags, open};
use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::fmt;
use std::marker::PhantomData;
use std::os::fd::BorrowedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{NonNull, null, null_mut};
use std::{fs, slice};

#[repr(C)]
#[derive(Clone, Copy)]
struct Bytes {
    size: usize,
    data: *const c_void,
}

#[repr(C)]
#[derive(Default)]
struct Stat {
    page: c_uint,
    depth: c_uint,
    branches: usize,
    leaves: usize,
    overflows: usize,
    entries: usize,
}

/// About the whole file
#[repr(C)]
struct Info {
    address: *mut c_void,
    limit: usize,
    last_page: usize,
    last_change: usize,
    most_readers: c_uint,
    readers: c_uint,
}

#[link(name = "lmdb")]
unsafe extern "C" {
    fn mdb_strerror(error: c_int) -> *const c_char;
    fn mdb_env_create(env: *mut *mut c_void) -> c_int;
    fn mdb_env_set_maxdbs(env: *mut c_void, count: c_uint) -> c_int;
    fn mdb_env_set_mapsize(env: *mut c_void, size: usize) -> c_int;
    fn mdb_env_open(env: *mut c_void, path: *const c_char, flags: c_uint, mode: c_uint) -> c_int;
    fn mdb_env_close(env: *mut c_void);
    fn mdb_env_get_fd(env: *mut c_void, file: *mut c_int) -> c_int;
    fn mdb_env_info(env: *mut c_void, info: *mut Info) -> c_int;
    fn mdb_reader_check(env: *mut c_void, dead: *mut c_int) -> c_int;
    fn mdb_txn_begin(env: *mut c_void, parent: *mut c_void, flags: c_uint, txn: *mut *mut c_void) -> c_int;
    fn mdb_txn_commit(txn: *mut c_void) -> c_int;
    fn mdb_txn_abort(txn: *mut c_void);
    fn mdb_dbi_open(txn: *mut c_void, name: *const c_char, flags: c_uint, table: *mut c_uint) -> c_int;
    fn mdb_stat(txn: *mut c_void, table: c_uint, stat: *mut Stat) -> c_int;
    fn mdb_get(txn: *mut c_void, table: c_uint, key: *mut Bytes, value: *mut Bytes) -> c_int;
    fn mdb_put(txn: *mut c_void, table: c_uint, key: *mut Bytes, value: *mut Bytes, flags: c_uint) -> c_int;
    fn mdb_del(txn: *mut c_void, table: c_uint, key: *mut Bytes, value: *mut Bytes) -> c_int;
    fn mdb_cursor_open(txn: *mut c_void, table: c_uint, cursor: *mut *mut c_void) -> c_int;
    fn mdb_cursor_close(cursor: *mut c_void);
    fn mdb_cursor_get(cursor: *mut c_void, key: *mut Bytes, value: *mut Bytes, what: c_uint) -> c_int;
}

const ONE_FILE: c_uint = 0x4000;
const READ_ONLY: c_uint = 0x2_0000;
const NOT_CLEARED: c_uint = 0x100_0000;
const CREATE: c_uint = 0x4_0000;
const NUMBERS: c_uint = 0x08;
/// One number has many others.
const MANY: c_uint = 0x04 | 0x10 | 0x20;
const NEXT: c_uint = 8;
/// The first key that isn't before this one
const FROM: c_uint = 17;

const NOT_FOUND: c_int = -30798;
/// Pages are missing, broken, or of something else.
const BROKEN: [c_int; 4] = [-30797, -30796, -30794, -30793];

/// The most that the file can grow to. Only addresses, no memory.
const LIMIT: usize = 256 << 30;
/// The file grows by this.
const PAGE: u64 = 4096;
/// Longer keys don't fit into LMDB.
pub const LONGEST_KEY: usize = 511;

#[derive(Debug)]
pub struct Problem(c_int);

impl Problem {
    /// Only a new index helps.
    pub fn is_broken(&self) -> bool { BROKEN.contains(&self.0) }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // SAFETY: It always gives a text that stays.
        write!(f, "{}", unsafe { CStr::from_ptr(mdb_strerror(self.0)) }.to_string_lossy())
    }
}

impl std::error::Error for Problem {}

fn check(result: c_int) -> Result<(), Problem> { if result == 0 { Ok(()) } else { Err(Problem(result)) } }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Table {
    /// From each word to the files that have it
    Files,
    /// The same with the places in the text
    Places,
    /// From each file to its words, those of its name, and those of its tags and the comment
    Words,
    NameWords,
    TagWords,
    /// From each folder to what is in it
    Inside,
    /// From each file to its folder and its name
    Names,
    Times,
    /// What programs show about a file, as JSON
    About,
    /// Files that nobody has looked into yet
    Unread,
    /// Files that can't be read
    Failed,
    /// From each time to the files that somebody changed then
    Changed,
}

pub const TABLES: [(Table, &CStr, c_uint); 12] = [
    (Table::Files, c"postingdb", 0),
    (Table::Places, c"positiondb", 0),
    (Table::Words, c"docterms", NUMBERS),
    (Table::NameWords, c"docfilenameterms", NUMBERS),
    (Table::TagWords, c"docxatrrterms", NUMBERS),
    (Table::Inside, c"idtree", NUMBERS),
    (Table::Names, c"idfilename", NUMBERS),
    (Table::Times, c"documenttimedb", NUMBERS),
    (Table::About, c"documentdatadb", NUMBERS),
    (Table::Unread, c"indexingleveldb", NUMBERS),
    (Table::Failed, c"failediddb", NUMBERS),
    (Table::Changed, c"mtimedb", NUMBERS | MANY),
];

/// The open file. One program may open it only once.
pub struct Store {
    env: NonNull<c_void>,
    tables: [c_uint; 12],
}

// SAFETY: LMDB lets every thread begin its own transactions. Only those stay in their thread.
unsafe impl Send for Store {}
// SAFETY: The same
unsafe impl Sync for Store {}

impl Drop for Store {
    fn drop(&mut self) {
        // SAFETY: Transactions borrow the store, so none is left.
        unsafe { mdb_env_close(self.env.as_ptr()) }
    }
}

impl Store {
    pub fn open(folder: &Path) -> Result<Self> {
        fs::create_dir_all(folder)?;
        let file = folder.join("index");
        if !file.try_exists()? {
            // On btrfs, a file that is written all over the place would end up in thousands of pieces.
            let _ = open(folder, OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC, Mode::empty()).and_then(|f| ioctl_setflags(&f, ioctl_getflags(&f)? | IFlags::NOCOW));
        }
        Self::with(&file, 0)
    }

    /// The same, but it has to be there already.
    pub fn open_known(folder: &Path) -> Result<Self> {
        ensure!(folder.join("index").try_exists()?, "there is no index");
        Self::with(&folder.join("index"), 0)
    }

    /// Only for looking. That works at once, whoever is writing. The file has to be there.
    pub fn open_to_look(folder: &Path) -> Result<Self> { Self::with(&folder.join("index"), READ_ONLY) }

    fn with(file: &Path, how: c_uint) -> Result<Self> {
        let mut env = null_mut();
        // SAFETY: It only writes the address of what it has made.
        check(unsafe { mdb_env_create(&mut env) })?;
        let mut store = Self { env: NonNull::new(env).context("no environment")?, tables: [0; 12] };
        let path = CString::new(file.as_os_str().as_bytes())?;
        let mut dead = 0;
        // SAFETY: The path ends with 0. When something goes wrong here, `store` closes it.
        unsafe {
            check(mdb_env_set_maxdbs(env, TABLES.len() as c_uint))?;
            check(mdb_env_set_mapsize(env, LIMIT))?;
            check(mdb_env_open(env, path.as_ptr(), ONE_FILE | NOT_CLEARED | how, 0o664))?;
            check(mdb_reader_check(env, &mut dead))?;
        }
        let new = if how == READ_ONLY { 0 } else { CREATE };
        let look = store.begin(how)?;
        let mut tables = [0; 12];
        for ((_, name, flags), table) in TABLES.iter().zip(&mut tables) {
            // SAFETY: The names end with 0, and nobody else is opening tables.
            check(unsafe { mdb_dbi_open(look.txn.as_ptr(), name.as_ptr(), flags | new, table) })?;
        }
        look.commit()?;
        store.tables = tables;
        Ok(store)
    }

    fn begin(&self, flags: c_uint) -> Result<Look<'_>> {
        let mut txn = null_mut();
        // SAFETY: The file is open as long as we are borrowed.
        check(unsafe { mdb_txn_begin(self.env.as_ptr(), null_mut(), flags, &mut txn) })?;
        Ok(Look { txn: NonNull::new(txn).context("no transaction")?, store: self, stays_here: PhantomData })
    }

    /// Everything the way that it is now, also when others write meanwhile
    pub fn look(&self) -> Result<Look<'_>> { self.begin(READ_ONLY) }

    /// How large the file is, in bytes. Some of it is empty.
    pub fn size(&self) -> Result<u64> {
        let mut info = Info { address: null_mut(), limit: 0, last_page: 0, last_change: 0, most_readers: 0, readers: 0 };
        // SAFETY: The file is open, and it only fills this in.
        check(unsafe { mdb_env_info(self.env.as_ptr(), &mut info) })?;
        // The first page is number 0.
        Ok((info.last_page as u64 + 1) * PAGE)
    }

    /// Whether the file still has a name. Without one, nobody will ever read what we write into it.
    pub fn is_there(&self) -> Result<bool> {
        let mut file = -1;
        // SAFETY: It only fills this in, and the file stays open as long as we are there.
        let file = unsafe {
            check(mdb_env_get_fd(self.env.as_ptr(), &mut file))?;
            BorrowedFd::borrow_raw(file)
        };
        Ok(fstat(file)?.st_nlink > 0)
    }

    /// Waits until nobody else writes. Whatever isn't committed never happened.
    pub fn change(&self) -> Result<Change<'_>> { Ok(Change(self.begin(0)?)) }
}

pub struct Look<'a> {
    txn: NonNull<c_void>,
    store: &'a Store,
    /// LMDB wants a transaction to end in the thread where it began.
    stays_here: PhantomData<*const ()>,
}

impl Drop for Look<'_> {
    fn drop(&mut self) {
        // SAFETY: `commit` forgets us, so this is still open.
        unsafe { mdb_txn_abort(self.txn.as_ptr()) }
    }
}

/// Numbers have to be where the processor can read them at once.
#[repr(align(8))]
struct Aligned([u8; 8]);

/// Hands the bytes to LMDB, which doesn't keep them.
fn with<T>(table: Table, bytes: &[u8], work: impl FnOnce(&mut Bytes) -> T) -> Result<T> {
    if matches!(table, Table::Files | Table::Places) {
        ensure!((1..=LONGEST_KEY).contains(&bytes.len()), "a key of {} bytes", bytes.len());
        return Ok(work(&mut Bytes { size: bytes.len(), data: bytes.as_ptr().cast() }));
    }
    ensure!(bytes.len() == if table == Table::Changed { 4 } else { 8 }, "a key of {} bytes", bytes.len());
    let mut number = Aligned([0; 8]);
    number.0[..bytes.len()].copy_from_slice(bytes);
    Ok(work(&mut Bytes { size: bytes.len(), data: number.0.as_ptr().cast() }))
}

impl Look<'_> {
    fn table(&self, table: Table) -> c_uint { self.store.tables[table as usize] }

    fn commit(self) -> Result<(), Problem> {
        let txn = self.txn.as_ptr();
        std::mem::forget(self);
        // SAFETY: It's gone after this, and so are we.
        check(unsafe { mdb_txn_commit(txn) })
    }

    pub fn get(&self, table: Table, key: &[u8]) -> Result<Option<&[u8]>> {
        let mut value = Bytes { size: 0, data: null() };
        // SAFETY: Both stay during the call.
        match with(table, key, |key| unsafe { mdb_get(self.txn.as_ptr(), self.table(table), key, &mut value) })? {
            NOT_FOUND => Ok(None),
            // SAFETY: It stays until the transaction ends or changes something, and that needs `&mut`.
            result => Ok(check(result).map(|()| Some(unsafe { value.bytes() }))?),
        }
    }

    pub fn contains(&self, table: Table, key: &[u8]) -> Result<bool> { Ok(self.get(table, key)?.is_some()) }

    fn stat(&self, table: Table) -> Result<Stat> {
        let mut stat = Stat::default();
        // SAFETY: It only fills this in.
        check(unsafe { mdb_stat(self.txn.as_ptr(), self.table(table), &mut stat) })?;
        Ok(stat)
    }

    pub fn count(&self, table: Table) -> Result<usize> { Ok(self.stat(table)?.entries) }

    /// How much of the file a table uses, in bytes
    pub fn size(&self, table: Table) -> Result<u64> {
        let stat = self.stat(table)?;
        Ok((stat.branches + stat.leaves + stat.overflows) as u64 * u64::from(stat.page))
    }

    /// Goes through a table from the start, until `each` has enough.
    pub fn each(&self, table: Table, each: impl FnMut(&[u8], &[u8]) -> bool) -> Result<()> { self.walk(table, None, each) }

    /// The same from a certain key on
    pub fn from(&self, table: Table, key: &[u8], each: impl FnMut(&[u8], &[u8]) -> bool) -> Result<()> {
        with(table, key, |key| self.walk(table, Some(*key), each))?
    }

    fn walk(&self, table: Table, mut start: Option<Bytes>, mut each: impl FnMut(&[u8], &[u8]) -> bool) -> Result<()> {
        let mut cursor = null_mut();
        // SAFETY: It's closed below, before the transaction ends.
        check(unsafe { mdb_cursor_open(self.txn.as_ptr(), self.table(table), &mut cursor) })?;
        let result = loop {
            let mut value = Bytes { size: 0, data: null() };
            let (mut key, what) = start.take().map_or((value, NEXT), |key| (key, FROM));
            // SAFETY: The cursor is open, and the key is what LMDB wants for this table.
            match unsafe { mdb_cursor_get(cursor, &mut key, &mut value, what) } {
                NOT_FOUND => break Ok(()),
                // SAFETY: `each` can't change anything meanwhile, and gives them back.
                0 if each(unsafe { key.bytes() }, unsafe { value.bytes() }) => {}
                0 => break Ok(()),
                error => break Err(Problem(error)),
            }
        };
        // SAFETY: Nobody has it any more.
        unsafe { mdb_cursor_close(cursor) };
        Ok(result?)
    }
}

impl Bytes {
    /// # Safety
    /// LMDB has filled it in, and what it points to stays for as long as the slice.
    unsafe fn bytes<'a>(self) -> &'a [u8] {
        // SAFETY: See above. An empty value may have no address.
        if self.size == 0 { &[] } else { unsafe { slice::from_raw_parts(self.data.cast(), self.size) } }
    }
}

pub struct Change<'a>(Look<'a>);

impl<'a> std::ops::Deref for Change<'a> {
    type Target = Look<'a>;

    fn deref(&self) -> &Look<'a> { &self.0 }
}

impl Change<'_> {
    pub fn put(&mut self, table: Table, key: &[u8], value: &[u8]) -> Result<()> {
        let mut number = Aligned([0; 8]);
        let mut bytes = Bytes { size: value.len(), data: value.as_ptr().cast() };
        if table == Table::Changed {
            ensure!(value.len() == 8, "a value of {} bytes", value.len());
            number.0.copy_from_slice(value);
            bytes.data = number.0.as_ptr().cast();
        }
        // SAFETY: Both stay during the call. It copies them.
        Ok(check(with(table, key, |key| unsafe { mdb_put(self.txn.as_ptr(), self.table(table), key, &mut bytes, 0) })?)?)
    }

    fn take(&mut self, table: Table, key: &[u8], value: *mut Bytes) -> Result<()> {
        // SAFETY: Both stay during the call.
        match with(table, key, |key| unsafe { mdb_del(self.txn.as_ptr(), self.table(table), key, value) })? {
            NOT_FOUND => Ok(()),
            result => Ok(check(result)?),
        }
    }

    /// Fine if it isn't there
    pub fn remove(&mut self, table: Table, key: &[u8]) -> Result<()> { self.take(table, key, null_mut()) }

    /// Only one of the files that belong to a time
    pub fn remove_one(&mut self, time: u32, id: u64) -> Result<()> {
        let id = Aligned(id.to_ne_bytes());
        self.take(Table::Changed, &time.to_ne_bytes(), &mut Bytes { size: 8, data: id.0.as_ptr().cast() })
    }

    pub fn commit(self) -> Result<()> { Ok(self.0.commit()?) }
}

/// Opens the index, or makes a new one if it's missing or broken. Also says whether it's new.
pub fn open_or_new(folder: &Path) -> Result<(Store, bool)> {
    let file = folder.join("index");
    let is_new = !file.try_exists()?;
    match Store::open(folder) {
        Ok(store) => Ok((store, is_new)),
        Err(e) if e.downcast_ref::<Problem>().is_some_and(Problem::is_broken) => {
            eprintln!("The index is broken ({e}). A new one takes its place.");
            remove(folder)?;
            Ok((Store::open(folder)?, true))
        }
        // For example a full disk. That's no reason to throw anything away.
        Err(e) => bail!("The index doesn't open: {e}"),
    }
}

pub fn remove(folder: &Path) -> Result<()> {
    // The other way round, somebody could begin a new index with the lock that goes away a moment later.
    for name in ["index-lock", "index"] {
        match fs::remove_file(folder.join(name)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let (store, is_new) = open_or_new(folder.path())?;
        assert!(is_new);
        let mut change = store.change()?;
        change.put(Table::Files, b"Fa", b"12345678")?;
        for id in [3u64, 1, 2, 1] {
            change.put(Table::Changed, &7u32.to_ne_bytes(), &id.to_ne_bytes())?;
        }
        change.remove_one(7, 2)?;
        change.remove_one(7, 9)?;
        change.put(Table::Unread, &5u64.to_ne_bytes(), b"")?;
        assert!(change.put(Table::Files, &[b'a'; 512], b"").is_err());
        assert!(change.put(Table::Files, b"", b"").is_err());
        // Nobody sees that before it's committed.
        assert!(!std::thread::scope(|s| s.spawn(|| store.look()?.contains(Table::Files, b"Fa")).join().unwrap())?);
        change.commit()?;
        let look = store.look()?;
        assert_eq!(look.get(Table::Files, b"Fa")?, Some(&b"12345678"[..]));
        assert_eq!(look.get(Table::Files, b"Fb")?, None);
        assert_eq!(look.get(Table::Unread, &5u64.to_ne_bytes())?, Some(&b""[..]));
        let mut ids = Vec::new();
        look.each(Table::Changed, |time, id| {
            ids.push((u32::from_ne_bytes(time.try_into().unwrap()), u64::from_ne_bytes(id.try_into().unwrap())));
            true
        })?;
        assert_eq!(ids, [(7, 1), (7, 3)]);
        assert_eq!((look.count(Table::Changed)?, look.count(Table::Times)?), (2, 0));
        assert_eq!((look.size(Table::Changed)?, look.size(Table::Times)?), (PAGE, 0));
        assert_eq!(store.size()?, fs::metadata(folder.path().join("index"))?.len());
        drop(look);
        store.change()?.put(Table::Files, b"Fb", b"")?;
        assert!(!store.look()?.contains(Table::Files, b"Fb")?);
        Ok(())
    }

    #[test]
    fn broken_ones_are_made_anew() -> Result<()> {
        let folder = tempfile::tempdir()?;
        fs::write(folder.path().join("index"), [7; 20_000])?;
        let (store, is_new) = open_or_new(folder.path())?;
        assert!(is_new);
        assert_eq!(store.look()?.count(Table::Words)?, 0);
        assert!(store.is_there()?);
        remove(folder.path())?;
        assert!(!store.is_there()?);
        drop(store);
        drop(open_or_new(folder.path())?);
        assert!(!open_or_new(folder.path())?.1);
        Ok(())
    }
}
