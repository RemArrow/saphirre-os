//! What the installer screens need to know about this computer.
use crate::{disk, install};
use anyhow::Result;
use saphirre_system::bundle;
use serde::Serialize;
use std::fs;

#[derive(Serialize)]
pub struct Choice {
    pub id: String,
    pub name: String,
}

#[derive(Serialize)]
pub struct Layout {
    pub id: String,
    pub name: String,
    pub variants: Vec<Choice>,
}

#[derive(Serialize)]
pub struct Probe {
    pub uefi: bool,
    pub disks: Vec<disk::Disk>,
    pub locales: Vec<String>,
    pub layouts: Vec<Layout>,
    pub timezones: Vec<String>,
    pub bundles: Vec<bundle::Bundle>,
}

/// Layouts and variants from xkeyboard-config's evdev.lst.
pub fn parse_layouts(text: &str) -> Vec<Layout> {
    let mut out: Vec<Layout> = Vec::new();
    let mut section = "";
    for l in text.lines() {
        if let Some(s) = l.strip_prefix("! ") {
            section = s.trim();
            continue;
        }
        let Some((id, name)) = l.trim().split_once(char::is_whitespace) else { continue };
        let name = name.trim();
        match section {
            "layout" if id != "custom" => out.push(Layout { id: id.into(), name: name.into(), variants: vec![] }),
            "variant" => {
                if let Some((layout, name)) = name.split_once(": ")
                    && let Some(l) = out.iter_mut().find(|l| l.id == layout)
                {
                    l.variants.push(Choice { id: id.into(), name: name.into() });
                }
            }
            _ => {}
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

pub fn probe() -> Result<Probe> {
    let locales = fs::read_to_string("/usr/share/i18n/SUPPORTED")
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .filter(|l| l.ends_with(".UTF-8"))
        .map(str::to_string)
        .collect();
    let mut timezones: Vec<String> = fs::read_to_string("/usr/share/zoneinfo/zone1970.tab")
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split('\t').nth(2))
        .map(str::to_string)
        .chain(["UTC".into()])
        .collect();
    timezones.sort();
    Ok(Probe {
        uefi: install::is_uefi(),
        disks: disk::list()?,
        locales,
        layouts: parse_layouts(&fs::read_to_string("/usr/share/X11/xkb/rules/evdev.lst").unwrap_or_default()),
        timezones,
        bundles: bundle::all()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_get_their_variants() {
        let l = parse_layouts("! model\n  pc105 Generic\n! layout\n  us              English (US)\n  de              German\n! variant\n  dvorak          us: English (Dvorak)\n");
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].id, "us");
        assert_eq!(l[0].variants[0].name, "English (Dvorak)");
    }
}
