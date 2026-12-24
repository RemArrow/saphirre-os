//! Collects everything that is written, below one data folder such as /usr/share or ~/.local/share.
use anyhow::{Context, Result};
use std::fs;
use std::path::PathBuf;

pub struct Out { root: PathBuf }

impl Out {
    pub fn new(root: PathBuf) -> Out { Out { root } }

    pub fn put(&mut self, path: &str, data: &[u8]) -> Result<()> {
        let to = self.root.join(path);
        fs::create_dir_all(to.parent().context("no folder")?)?;
        fs::write(&to, data).with_context(|| format!("could not write {}", to.display()))
    }

    pub fn json(&mut self, path: &str, value: &serde_json::Value) -> Result<()> {
        self.put(path, (serde_json::to_string_pretty(value)? + "\n").as_bytes())
    }
}
