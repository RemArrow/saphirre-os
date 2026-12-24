//! Reading disks and working out partition layouts. Nothing here writes.
use anyhow::{Context, Result, bail};
use saphirre_system::run;
use serde::{Deserialize, Serialize};

pub const MIB: u64 = 1 << 20;
pub const GIB: u64 = 1 << 30;
/// Room for kernels, their boot images and the copies that snapshots need.
pub const ESP_SIZE: u64 = 2 * GIB;
pub const MIN_SPACE: u64 = 30 * GIB;

const TYPE_BIOS: &str = "21686148-6449-6E6F-744E-656564454649";
const TYPE_ESP: &str = "C12A7328-F81F-11D2-BA4B-00A0C93EC93B";
const TYPE_ROOT: &str = "4F68BCE3-E8CD-4DB1-96E7-FBCAF984B709";

#[derive(Debug, Clone, Serialize)]
pub struct Partition {
    pub path: String,
    pub size: u64,
    pub fstype: String,
    pub label: String,
    /// Plain description, such as "Windows (NTFS)".
    pub about: String,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct Region {
    pub start: u64,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Disk {
    pub path: String,
    pub id: String,
    pub model: String,
    pub size: u64,
    pub table: String,
    pub removable: bool,
    pub partitions: Vec<Partition>,
    pub largest_free: Option<Region>,
    /// The kernel's counter for this disk. Another disk under the same name has another number.
    #[serde(skip)]
    pub seq: String,
    /// Why this disk can't be used, or empty.
    pub blocked: String,
}

#[derive(Deserialize)]
struct Lsblk {
    blockdevices: Vec<Dev>,
}

#[derive(Deserialize)]
struct Dev {
    path: String,
    #[serde(rename = "type")]
    kind: String,
    size: u64,
    model: Option<String>,
    serial: Option<String>,
    wwn: Option<String>,
    pttype: Option<String>,
    ptuuid: Option<String>,
    fstype: Option<String>,
    label: Option<String>,
    parttypename: Option<String>,
    #[serde(default)]
    rm: bool,
    #[serde(default)]
    ro: bool,
    #[serde(default)]
    mountpoints: Vec<Option<String>>,
    #[serde(default)]
    children: Vec<Dev>,
}

impl Dev {
    /// Mounted, used as swap, or opened by something (encryption, LVM, RAID).
    fn in_use(&self) -> bool {
        self.mountpoints.iter().flatten().next().is_some()
            || self.children.iter().any(|c| c.kind != "part" || c.in_use())
    }
    fn has_label(&self, label: &str) -> bool {
        self.label.as_deref() == Some(label) || self.children.iter().any(|c| c.has_label(label))
    }
}

fn describe(d: &Dev) -> String {
    let kind = d.parttypename.as_deref().unwrap_or("");
    match (d.fstype.as_deref().unwrap_or(""), kind) {
        ("ntfs", _) => "Windows (NTFS)".into(),
        ("BitLocker", _) => "Windows (BitLocker)".into(),
        ("vfat", k) if k.contains("EFI") => "Boot partition".into(),
        ("crypto_LUKS", _) => "Encrypted Linux".into(),
        ("ext4" | "btrfs" | "xfs", _) => "Linux".into(),
        ("swap", _) => "Linux swap".into(),
        ("", "") => "Unknown".into(),
        ("", k) => k.into(),
        (f, _) => f.into(),
    }
}

/// Free regions from `parted -m unit B print free`.
pub fn parse_free(text: &str) -> Vec<Region> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.trim_end_matches(';').split(':').collect();
            let bytes = |s: &str| s.strip_suffix('B')?.parse::<u64>().ok();
            if f.len() < 5 || f[4] != "free" {
                return None;
            }
            // Stay on 1 MiB boundaries, and clear of the tables at both ends.
            let start = bytes(f[1])?.max(MIB).next_multiple_of(MIB);
            let end = (bytes(f[2])? + 1) / MIB * MIB;
            (end > start).then(|| Region { start, size: end - start })
        })
        .collect()
}

pub fn list() -> Result<Vec<Disk>> {
    // Without --tree, partitions come out as a flat list next to the disks, and
    // mounted ones would go unnoticed.
    let json = run(
        "lsblk",
        &["-J", "-b", "--tree", "-o", "PATH,TYPE,SIZE,MODEL,SERIAL,WWN,PTTYPE,PTUUID,FSTYPE,LABEL,PARTTYPENAME,RM,RO,MOUNTPOINTS"],
    )?;
    let live = std::fs::read_to_string("/proc/cmdline")
        .unwrap_or_default()
        .split_whitespace()
        .find_map(|w| w.strip_prefix("saphirre.live=").map(str::to_string));
    let free = |path: &str| run("parted", &["-m", "-s", path, "unit", "B", "print", "free"]).unwrap_or_default();
    parse(&json, live.as_deref(), free, diskseq)
}

/// Counts up for every disk the kernel sees, so a swapped disk never matches.
pub fn diskseq(path: &str) -> String {
    let name = path.trim_start_matches("/dev/");
    std::fs::read_to_string(format!("/sys/class/block/{name}/diskseq")).unwrap_or_default().trim().to_string()
}

fn parse(json: &str, live: Option<&str>, free: impl Fn(&str) -> String, seq: impl Fn(&str) -> String) -> Result<Vec<Disk>> {
    let devs: Lsblk = serde_json::from_str(json).context("reading lsblk output")?;
    if devs.blockdevices.iter().any(|d| d.kind == "part") {
        bail!("could not tell which partitions belong to which disk");
    }
    let mut disks = Vec::new();
    for d in devs.blockdevices {
        if d.kind != "disk" || d.path.starts_with("/dev/zram") || d.path.starts_with("/dev/fd") || d.size == 0 {
            continue;
        }
        if live.is_some_and(|l| d.has_label(l)) {
            continue; // the USB stick we are running from
        }
        let number = seq(&d.path);
        let blocked = if number.is_empty() {
            "This disk can't be identified reliably"
        } else if d.ro {
            "This disk is read-only"
        } else if d.in_use() {
            "This disk is in use"
        } else if d.size < MIN_SPACE {
            "This disk is too small (30 GB needed)"
        } else {
            ""
        };
        disks.push(Disk {
            id: [&d.serial, &d.wwn, &d.ptuuid]
                .iter()
                .map(|v| v.as_deref().unwrap_or("-").trim())
                .chain([d.size.to_string().as_str(), &number])
                .collect::<Vec<_>>()
                .join("|"),
            model: d.model.as_deref().unwrap_or("Disk").trim().to_string(),
            size: d.size,
            table: d.pttype.clone().unwrap_or_default(),
            removable: d.rm,
            partitions: d
                .children
                .iter()
                .filter(|c| c.kind == "part")
                .map(|c| Partition {
                    path: c.path.clone(),
                    size: c.size,
                    fstype: c.fstype.clone().unwrap_or_default(),
                    label: c.label.clone().unwrap_or_default(),
                    about: describe(c),
                })
                .collect(),
            largest_free: parse_free(&free(&d.path)).into_iter().max_by_key(|r| r.size),
            blocked: blocked.into(),
            seq: number,
            path: d.path,
        });
    }
    Ok(disks)
}

/// PARTUUIDs chosen up front, so the new partitions can be found by a name
/// that nothing else on the machine can have.
pub struct NewIds {
    pub bios: String,
    pub esp: String,
    pub root: String,
}

pub fn erase_script(ids: &NewIds) -> String {
    format!(
        "label: gpt\n\
         size=1MiB, type={TYPE_BIOS}, uuid={}, name=\"Saphirre BIOS boot\"\n\
         size={}MiB, type={TYPE_ESP}, uuid={}, name=\"Saphirre boot\"\n\
         type={TYPE_ROOT}, uuid={}, name=\"Saphirre\"\n",
        ids.bios,
        ESP_SIZE / MIB,
        ids.esp,
        ids.root
    )
}

/// Partitions for the largest free region. Uses our own boot partition, so
/// another system's boot files are never touched.
pub fn alongside_script(disk: &Disk, ids: &NewIds, sector: u64) -> Result<String> {
    if disk.table != "gpt" {
        bail!("This disk uses an old partition table, so Saphirre can't be installed next to another system on it.");
    }
    let r = disk
        .largest_free
        .filter(|r| r.size >= MIN_SPACE)
        .context("There isn't enough unused space on this disk. Make a partition smaller from the other system first; Saphirre needs 30 GB.")?;
    let (esp, root) = (r.start + MIB, r.start + MIB + ESP_SIZE);
    let s = |b: u64| b / sector;
    Ok(format!(
        "start={}, size={}, type={TYPE_BIOS}, uuid={}, name=\"Saphirre BIOS boot\"\n\
         start={}, size={}, type={TYPE_ESP}, uuid={}, name=\"Saphirre boot\"\n\
         start={}, size={}, type={TYPE_ROOT}, uuid={}, name=\"Saphirre\"\n",
        s(r.start), s(MIB), ids.bios,
        s(esp), s(ESP_SIZE), ids.esp,
        s(root), s(r.start + r.size - root), ids.root
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids() -> NewIds {
        NewIds { bios: "b".into(), esp: "e".into(), root: "r".into() }
    }

    fn disk(table: &str, free: Option<Region>) -> Disk {
        Disk {
            path: "/dev/sda".into(), id: "i".into(), model: "m".into(), size: 500 * GIB, table: table.into(),
            removable: false, partitions: vec![], largest_free: free, blocked: String::new(),
            seq: String::new(),
        }
    }

    const LSBLK: &str = include_str!("../tests/lsblk.json");

    fn disks(live: Option<&str>) -> Vec<Disk> {
        parse(LSBLK, live, |_| String::new(), |_| "3".into()).unwrap()
    }

    #[test]
    fn disks_in_use_are_blocked() {
        let d = disks(None);
        let blocked = |p: &str| d.iter().find(|d| d.path == p).unwrap().blocked.as_str();
        assert_eq!(blocked("/dev/nvme0n1"), "This disk is in use"); // mounted partitions
        assert_eq!(blocked("/dev/sdb"), "This disk is in use"); // opened LUKS, nothing mounted
        assert_eq!(blocked("/dev/sda"), ""); // idle Windows disk
        assert_eq!(d.iter().find(|d| d.path == "/dev/sda").unwrap().partitions.len(), 2);
    }

    #[test]
    fn the_live_stick_is_not_offered() {
        assert!(disks(None).iter().any(|d| d.path == "/dev/sdc"));
        assert!(!disks(Some("SAPHIRRE_X")).iter().any(|d| d.path == "/dev/sdc"));
    }

    #[test]
    fn flat_output_is_refused() {
        let flat = r#"{"blockdevices":[{"path":"/dev/sda","type":"disk","size":1},{"path":"/dev/sda1","type":"part","size":1}]}"#;
        assert!(parse(flat, None, |_| String::new(), |_| "1".into()).is_err());
    }

    #[test]
    fn replacing_a_disk_changes_its_id() {
        let id = |s: &'static str| parse(LSBLK, None, |_| String::new(), move |_| s.into()).unwrap()[0].id.clone();
        assert_ne!(id("3"), id("4"));
    }

    #[test]
    fn free_space_is_aligned_inside_the_region() {
        let text = "BYT;\n/dev/sda:500107862016B:scsi:512:512:gpt:X:;\n1:17408B:1048575B:1031168B:free;\n1:1048576B:105906175B:104857600B:fat32:EFI:boot, esp;\n1:105906176B:64424509439B:64318603264B:free;\n1:64424509940B:64424509999B:60B:free;\n";
        let r = parse_free(text);
        assert_eq!(r, vec![Region { start: 101 * MIB, size: 61440 * MIB - 101 * MIB }]);
    }

    #[test]
    fn alongside_stays_inside_the_free_region() {
        let r = Region { start: 100 * MIB, size: 40 * GIB };
        for sector in [512, 4096] {
            let script = alongside_script(&disk("gpt", Some(r)), &ids(), sector).unwrap();
            let mut at = r.start / sector;
            for line in script.lines() {
                let num = |k: &str| -> u64 {
                    line.split(", ").find_map(|f| f.strip_prefix(k)).unwrap().parse().unwrap()
                };
                assert_eq!(num("start="), at, "no gaps or overlaps");
                at += num("size=");
            }
            assert_eq!(at, (r.start + r.size) / sector);
        }
    }

    #[test]
    fn alongside_refuses_small_space_and_old_tables() {
        let big = Some(Region { start: MIB, size: 40 * GIB });
        assert!(alongside_script(&disk("dos", big), &ids(), 512).is_err());
        assert!(alongside_script(&disk("gpt", None), &ids(), 512).is_err());
        assert!(alongside_script(&disk("gpt", Some(Region { start: MIB, size: GIB })), &ids(), 512).is_err());
    }
}
