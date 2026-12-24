//! Optional software sets that can be added and removed as a whole.
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

const DIR: &str = "/usr/share/saphirre/bundles";
const ADDED: &str = "/etc/saphirre/bundles";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bundle {
    pub id: String,
    pub name: String,
    pub detail: String,
    /// Ticked by default in the installer.
    pub default: bool,
    /// Shown underneath another bundle.
    #[serde(default)]
    pub parent: Option<String>,
    pub packages: Vec<String>,
    /// Commands for tools that aren't in Arch's repos; shown to the person, never run for them.
    #[serde(default)]
    pub notes: Vec<String>,
}

pub fn all() -> Result<Vec<Bundle>> {
    let mut out = Vec::new();
    for e in fs::read_dir(DIR).with_context(|| format!("reading {DIR}"))? {
        let p = e?.path();
        let b: Bundle = serde_json::from_str(&fs::read_to_string(&p)?).with_context(|| format!("reading {}", p.display()))?;
        out.push((p, b));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out.into_iter().map(|(_, b)| b).collect())
}

pub fn find(id: &str) -> Result<Bundle> {
    all()?.into_iter().find(|b| b.id == id).with_context(|| format!("there is no bundle called {id}"))
}

pub fn added() -> Vec<String> {
    let text = fs::read_to_string(ADDED).unwrap_or_default();
    text.lines().filter(|l| !l.is_empty()).map(str::to_string).collect()
}

pub fn record(list: &[String]) -> Result<()> {
    crate::write_atomic(Path::new(ADDED), format!("{}\n", list.join("\n")).as_bytes())
}

/// Packages to remove with a bundle: those no other added bundle still needs.
pub fn removable(bundle: &Bundle, others: &[Bundle]) -> Vec<String> {
    let needed = |p: &String| others.iter().any(|o| o.id != bundle.id && o.packages.contains(p));
    bundle.packages.iter().filter(|p| !needed(p)).cloned().collect()
}

/// Graphics driver packages for the PCI devices in this machine.
pub fn driver_packages(modalias_vendor_ids: &[(String, String)]) -> Vec<&'static str> {
    // Turing (0x1e00) and newer work with NVIDIA's open kernel modules. Older
    // cards stay on nouveau, which is already installed.
    let turing_or_newer = modalias_vendor_ids
        .iter()
        .any(|(v, d)| v == "0x10de" && u32::from_str_radix(d.trim_start_matches("0x"), 16).is_ok_and(|d| d >= 0x1e00));
    if turing_or_newer {
        vec!["nvidia-open-dkms", "nvidia-utils", "lib32-nvidia-utils", "linux-zen-headers", "linux-lts-headers"]
    } else {
        vec![]
    }
}

/// (vendor, device) of every display controller.
pub fn display_devices() -> Vec<(String, String)> {
    let read = |p: &Path, f: &str| fs::read_to_string(p.join(f)).map(|s| s.trim().to_string()).unwrap_or_default();
    let Ok(dir) = fs::read_dir("/sys/bus/pci/devices") else { return vec![] };
    dir.flatten()
        .map(|e| e.path())
        .filter(|p| read(p, "class").starts_with("0x03"))
        .map(|p| (read(&p, "vendor"), read(&p, "device")))
        .collect()
}

pub fn check_ids(ids: &[String]) -> Result<Vec<Bundle>> {
    if ids.is_empty() {
        bail!("which bundle? See: saphirre-bundle list");
    }
    ids.iter().map(|i| find(i)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(id: &str, p: &[&str]) -> Bundle {
        Bundle {
            id: id.into(), name: id.into(), detail: String::new(), default: false, parent: None,
            packages: p.iter().map(|s| s.to_string()).collect(), notes: vec![],
        }
    }

    #[test]
    fn shared_packages_stay() {
        let (g, d) = (b("gaming", &["steam", "git"]), b("dev", &["git", "gdb"]));
        assert_eq!(removable(&g, &[g.clone(), d]), vec!["steam"]);
    }

    #[test]
    fn nvidia_driver_only_for_supported_cards() {
        let v = |d: &str| vec![("0x10de".to_string(), d.to_string())];
        assert!(!driver_packages(&v("0x2187")).is_empty()); // GTX 1650 Super
        assert!(driver_packages(&v("0x1b81")).is_empty()); // GTX 1070
        assert!(driver_packages(&[("0x8086".into(), "0x3ea0".into())]).is_empty());
    }

    #[test]
    fn shipped_bundles_parse() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/saphirre-base/files/usr/share/saphirre/bundles");
        let mut n = 0;
        for e in fs::read_dir(dir).unwrap() {
            serde_json::from_str::<Bundle>(&fs::read_to_string(e.unwrap().path()).unwrap()).unwrap();
            n += 1;
        }
        assert!(n >= 2);
    }
}
