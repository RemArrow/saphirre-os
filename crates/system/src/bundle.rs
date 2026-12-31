//! Optional software sets that can be added and removed as a whole.
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::{fs, path::Path};

const DIR: &str = "/usr/share/saphirre/bundles";
const ADDED: &str = "/etc/saphirre/bundles.json";

/// Bundle name, and the packages that were not on the system before it.
pub type Added = BTreeMap<String, Vec<String>>;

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
    /// Groups the people on this computer need to be in to use it fully.
    #[serde(default)]
    pub groups: Vec<String>,
    /// Shown to the person at the end.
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

pub fn added() -> Result<Added> {
    match fs::read_to_string(ADDED) {
        Ok(t) => serde_json::from_str(&t).with_context(|| format!("reading {ADDED}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Added::new()),
        Err(e) => Err(e).with_context(|| format!("reading {ADDED}")),
    }
}

pub fn save(added: &Added) -> Result<()> {
    crate::write_atomic(Path::new(ADDED), &serde_json::to_vec_pretty(added)?)
}

/// Packages of `bundle` that are not installed yet.
pub fn introduced(bundle: &Bundle, installed: &HashSet<String>) -> Vec<String> {
    bundle.packages.iter().filter(|p| !installed.contains(*p)).cloned().collect()
}

/// What to remove with bundle `id`: the packages it brought in, except those
/// another added bundle lists. Those move over to that bundle.
pub fn take_out(added: &mut Added, id: &str, all: &[Bundle]) -> Result<Vec<String>> {
    let mine = added.remove(id).with_context(|| format!("you don't have the bundle {id}"))?;
    let mut remove = Vec::new();
    for p in mine {
        let heir = all.iter().find(|b| added.contains_key(&b.id) && b.packages.contains(&p));
        match heir {
            Some(b) => added.get_mut(&b.id).unwrap().push(p),
            None => remove.push(p),
        }
    }
    Ok(remove)
}

/// Who is in the group `name`, from the text of /etc/group.
fn members(groups: &str, name: &str) -> Vec<String> {
    let line = groups.lines().find(|l| l.split(':').next() == Some(name));
    line.and_then(|l| l.split(':').nth(3)).unwrap_or_default().split(',').filter(|m| !m.is_empty()).map(String::from).collect()
}

/// Everyone who may administer this computer joins the bundle's groups.
pub fn join_groups(bundle: &Bundle) -> Result<()> {
    let groups = fs::read_to_string("/etc/group").context("reading /etc/group")?;
    for g in &bundle.groups {
        let there = members(&groups, g);
        for person in members(&groups, "wheel").iter().filter(|p| !there.contains(p)) {
            crate::run("gpasswd", &["-a", person, g])?;
        }
    }
    Ok(())
}

/// Graphics driver packages for the PCI devices in this machine.
pub fn driver_packages(modalias_vendor_ids: &[(String, String)]) -> Vec<&'static str> {
    let cards = modalias_vendor_ids.iter().filter(|(v, _)| v == "0x10de").filter_map(|(_, d)| u32::from_str_radix(d.trim_start_matches("0x"), 16).ok());
    match cards.filter(|d| *d >= 0x1340).min() {
        // Maxwell, Pascal and Volta only work with the 580 driver, which we package ourselves. It also knows newer cards.
        Some(..0x1e00) => vec!["nvidia-580xx-dkms", "nvidia-580xx-utils", "lib32-nvidia-580xx-utils", "linux-zen-headers", "linux-lts-headers"],
        // Turing and newer work with NVIDIA's open kernel modules.
        Some(_) => vec!["nvidia-open-dkms", "nvidia-utils", "lib32-nvidia-utils", "linux-zen-headers", "linux-lts-headers"],
        // Older cards stay on nouveau, which is already installed.
        None => vec![],
    }
}

/// What a virtual machine needs to work with the computer it runs on, such as a shared clipboard, and the service to
/// switch on for it. `product` is what the firmware calls the machine.
pub fn guest_tools(product: &str) -> Option<(&'static str, &'static str)> {
    (product.trim() == "VirtualBox").then_some(("virtualbox-guest-utils", "vboxservice.service"))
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
            packages: p.iter().map(|s| s.to_string()).collect(), groups: vec![], notes: vec![],
        }
    }

    #[test]
    fn only_virtualbox_gets_its_guest_tools() {
        assert_eq!(guest_tools("VirtualBox\n"), Some(("virtualbox-guest-utils", "vboxservice.service")));
        assert_eq!(guest_tools("ThinkPad T480"), None);
        assert_eq!(guest_tools(""), None);
    }

    #[test]
    fn shared_and_older_packages_stay() {
        let all = [b("gaming", &["steam", "git"]), b("dev", &["git", "gdb", "python"])];
        let mut installed: HashSet<String> = ["python".to_string()].into();
        let mut added = Added::new();
        for x in &all {
            let new = introduced(x, &installed);
            installed.extend(new.clone());
            added.insert(x.id.clone(), new);
        }
        assert_eq!(added["dev"], ["gdb"]); // python was there before, git came with gaming
        assert_eq!(take_out(&mut added, "gaming", &all).unwrap(), ["steam"]);
        assert_eq!(take_out(&mut added, "dev", &all).unwrap(), ["gdb", "git"]);
        assert!(take_out(&mut added, "dev", &all).is_err());
    }

    #[test]
    fn finds_the_people_in_a_group() {
        let text = "root:x:0:\nwheel:x:998:sam,kim\ngamemode:x:970:\n";
        assert_eq!(members(text, "wheel"), ["sam", "kim"]);
        assert!(members(text, "gamemode").is_empty() && members(text, "none").is_empty());
    }

    #[test]
    fn nvidia_driver_only_for_supported_cards() {
        let v = |d: &str| ("0x10de".to_string(), d.to_string());
        let first = |cards: &[(String, String)]| driver_packages(cards).first().copied();
        assert_eq!(first(&[v("0x2187")]), Some("nvidia-open-dkms")); // GTX 1650 Super
        assert_eq!(first(&[v("0x1b80")]), Some("nvidia-580xx-dkms")); // GTX 1080
        assert_eq!(first(&[v("0x1380")]), Some("nvidia-580xx-dkms")); // GTX 750 Ti
        assert_eq!(first(&[v("0x1287")]), None); // GT 730
        assert_eq!(first(&[v("0x2187"), v("0x1b80"), v("0x1287")]), Some("nvidia-580xx-dkms"));
        assert_eq!(first(&[("0x8086".into(), "0x3ea0".into()), ("0x1002".into(), "0x1b80".into())]), None);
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
