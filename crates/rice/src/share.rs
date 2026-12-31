//! One file per rice, for sharing: a .rice file is a compressed tar archive of its folder.
use crate::apply::Places;
use crate::model::{Rice, valid_id};
use anyhow::{Context, Result, bail, ensure};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use tar::EntryType;

const MOST_BYTES: u64 = 200 << 20;
const MOST_FILES: usize = 2000;

/// What the user has to agree to first. Nothing was changed when this comes back.
#[derive(Debug)]
pub enum Ask {
    /// The rice contains programs.
    Code { name: String, author: String, folders: String },
    /// There is already a file where the rice would be saved.
    Overwrite(PathBuf),
}

impl Ask {
    pub(crate) fn code(rice: &Rice) -> Ask {
        Ask::Code { name: rice.m.name.clone(), author: rice.m.author.clone(), folders: rice.code().join(", ") }
    }
}

impl std::fmt::Display for Ask {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Ask::Code { name, author, folders } => write!(f, "{name} is a full rice: it contains programs ({folders}) that can do anything you can do. If you trust {}, run this again with --allow-code",
                if author.is_empty() { "its author" } else { author }),
            Ask::Overwrite(file) => write!(f, "{} is already there", file.display()),
        }
    }
}

impl std::error::Error for Ask {}

/// How much is in a folder, as (bytes, files and folders).
fn measure(dir: &Path) -> Result<(u64, usize)> {
    let (mut bytes, mut files) = (0, 1);
    for e in fs::read_dir(dir)? {
        let e = e?;
        let kind = e.file_type()?;
        // The importer refuses anything else, so such a file would be of no use.
        ensure!(kind.is_dir() || kind.is_file(), "{} is not a normal file", e.path().display());
        let (b, f) = if kind.is_dir() { measure(&e.path())? } else { (e.metadata()?.len(), 1) };
        (bytes, files) = (bytes + b, files + f);
    }
    Ok((bytes, files))
}

/// Whether something may be saved there. Replacing a link would leave what it points to as it was.
fn free(to: &Path, replace: bool) -> Result<()> {
    let Ok(there) = fs::symlink_metadata(to) else { return Ok(()) };
    ensure!(there.is_file(), "{} is a link or not a file; save under another name", to.display());
    ensure!(replace, Ask::Overwrite(to.to_path_buf()));
    Ok(())
}

/// Only replace a file when the user has agreed to that.
pub fn export(rice: &Rice, to: &Path, replace: bool) -> Result<()> {
    let folder = to.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    // The archive would contain itself, and the extra file would make a theme unusable.
    ensure!(!folder.canonicalize()?.starts_with(rice.dir.canonicalize()?), "save the file outside the rice's own folder");
    free(to, replace)?;
    let (bytes, files) = measure(&rice.dir)?;
    ensure!(bytes <= MOST_BYTES, "{} is {} MiB, and a rice to share can be {} at most", rice.dir.display(), bytes >> 20, MOST_BYTES >> 20);
    ensure!(files <= MOST_FILES, "{} contains {files} files and folders, and a rice to share can have {MOST_FILES} at most", rice.dir.display());
    // Finish beside the destination so a failed write leaves the previous copy intact.
    let file = tempfile::NamedTempFile::new_in(folder).with_context(|| format!("could not save in {}", folder.display()))?;
    let mut tar = tar::Builder::new(GzEncoder::new(file, Compression::default()));
    // Links would point somewhere else on another computer.
    tar.follow_symlinks(false);
    // The importer only knows whole files, not ones with holes.
    tar.sparse(false);
    tar.append_dir_all(&rice.id, &rice.dir)?;
    let file = tar.into_inner()?.finish()?;
    file.as_file().sync_all()?;
    // Packing takes a while, and something may have appeared in the meantime.
    free(to, replace)?;
    let saved = if replace { file.persist(to) } else { file.persist_noclobber(to) };
    if saved.as_ref().is_err_and(|e| e.error.kind() == std::io::ErrorKind::AlreadyExists) { bail!(Ask::Overwrite(to.to_path_buf())); }
    saved.map_err(|e| e.error).with_context(|| format!("could not save {}", to.display()))?;
    Ok(())
}

/// Unpack a .rice file or copy a folder into the user's rices. Nothing is applied. Returns the checked rice.
/// One with programs only gets in when the user has agreed to that.
pub fn install(p: &Places, from: &Path, replace: bool, allow_code: bool) -> Result<Rice> {
    let root = p.rices();
    fs::create_dir_all(&root)?;
    let staging = root.join(format!(".new-{}", std::process::id()));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir(&staging)?;
    let result = (|| {
        let id = if from.is_dir() { copy(from, &staging)? } else { unpack(from, &staging)? };
        // Loading checks the contents before it can be seen by anything else.
        let rice = Rice::load(&staging.join(&id))?;
        ensure!(allow_code || rice.code().is_empty(), Ask::code(&rice));
        let to = root.join(&id);
        if to.exists() {
            ensure!(replace, "you already have a rice called {id}; use --replace to overwrite it");
            fs::rename(&to, staging.join(".old"))?;
        }
        if let Err(e) = fs::rename(staging.join(&id), &to) {
            if staging.join(".old").exists() {
                fs::rename(staging.join(".old"), &to).with_context(|| format!("your rice {id} is now in {}", staging.join(".old").display()))?;
            }
            return Err(e.into());
        }
        // The new one is in place, so the old one can go.
        let _ = fs::remove_dir_all(staging.join(".old"));
        Rice::load(&to)
    })();
    // Never with the user's old rice still inside.
    if !staging.join(".old").exists() { let _ = fs::remove_dir_all(&staging); }
    result
}

fn copy(from: &Path, staging: &Path) -> Result<String> {
    let id = Rice::load(&from.canonicalize()?)?.id;
    fn walk(from: &Path, to: &Path) -> Result<()> {
        fs::create_dir(to)?;
        for e in fs::read_dir(from)? {
            let e = e?;
            let kind = e.file_type()?;
            ensure!(kind.is_dir() || kind.is_file(), "{} is not a normal file", e.path().display());
            if kind.is_dir() { walk(&e.path(), &to.join(e.file_name()))?; } else { fs::copy(e.path(), to.join(e.file_name()))?; }
        }
        Ok(())
    }
    walk(from, &staging.join(&id))?;
    Ok(id)
}

fn unpack(from: &Path, staging: &Path) -> Result<String> {
    let file = File::open(from).with_context(|| format!("could not open {}", from.display()))?;
    let mut tar = tar::Archive::new(GzDecoder::new(file).take(MOST_BYTES + (MOST_FILES as u64) * 1024));
    let (mut id, mut bytes, mut files) = (None::<String>, 0, 0);
    for entry in tar.entries().context("this is not a .rice file")? {
        let mut entry = entry.context("this .rice file is damaged")?;
        let path = entry.path()?.into_owned();
        let mut parts = path.components();
        let Some(Component::Normal(top)) = parts.next() else { bail!("{} is not allowed in a rice", path.display()) };
        ensure!(parts.all(|c| matches!(c, Component::Normal(_))), "{} is not allowed in a rice", path.display());
        let top = top.to_str().filter(|t| valid_id(t)).context("the folder in this file can't be a rice id")?;
        ensure!(id.get_or_insert_with(|| top.to_string()) == top, "this file contains more than one rice");
        files += 1;
        bytes += entry.size();
        ensure!(bytes <= MOST_BYTES && files <= MOST_FILES, "this rice is too big");
        let to = staging.join(&path);
        match entry.header().entry_type() {
            EntryType::Directory => fs::create_dir_all(&to)?,
            EntryType::Regular => {
                fs::create_dir_all(to.parent().context("no folder")?)?;
                // Copied by hand, so that no permissions, owners or links come along.
                std::io::copy(&mut entry, &mut File::create_new(&to)?)?;
            }
            _ => bail!("{} is not a normal file", path.display()),
        }
    }
    id.context("this .rice file is empty")
}

/// A new rice of the user's own, copied from another one.
pub fn start(p: &Places, from: &Rice, id: &str) -> Result<std::path::PathBuf> {
    ensure!(valid_id(id), "a rice's name uses lowercase letters, digits and dashes");
    let to = p.rices().join(id);
    ensure!(!to.exists(), "you already have a rice called {id}");
    let text = fs::read_to_string(from.dir.join("rice.toml"))?;
    let mut done = false;
    let text: String = text.lines().map(|l| {
        if !done && l.starts_with("name") { done = true; return format!("name = \"{id}\"\n"); }
        format!("{l}\n")
    }).collect();
    fs::create_dir_all(&to)?;
    if let Some(f) = &from.m.wallpaper.file { fs::copy(from.dir.join(f), to.join(f))?; }
    fs::write(to.join("rice.toml"), text)?;
    Rice::load(&to)?;
    Ok(to)
}
