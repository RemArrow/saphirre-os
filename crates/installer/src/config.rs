use anyhow::{Result, bail};
use serde::Deserialize;

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Erase the whole disk.
    Erase,
    /// Use unallocated space; leave every existing partition alone.
    Alongside,
    /// Use partitions the person picked.
    Manual,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Manual {
    /// Will be formatted.
    pub root: String,
    /// Existing FAT32 boot partition. Files on it are kept.
    pub esp: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub disk: String,
    /// The disk's `id` from `probe`. The install stops if the disk behind the
    /// name is no longer the one that was shown.
    pub disk_id: String,
    pub mode: Mode,
    #[serde(default)]
    pub manual: Option<Manual>,
    /// Passphrase; absent means no encryption.
    #[serde(default)]
    pub encryption: Option<String>,
    pub locale: String,
    pub layout: String,
    #[serde(default)]
    pub variant: String,
    pub timezone: String,
    #[serde(default)]
    pub full_name: String,
    pub username: String,
    pub password: String,
    pub hostname: String,
    #[serde(default)]
    pub autologin: bool,
    #[serde(default)]
    pub bundles: Vec<String>,
    /// Added to the kernel command line. Used by the automated tests.
    #[serde(default)]
    pub extra_cmdline: String,
}

const RESERVED: &[&str] = &[
    "root", "bin", "daemon", "mail", "ftp", "http", "nobody", "dbus", "live", "alpm", "polkitd", "git", "wheel", "audio", "video",
    "input", "storage", "users", "games", "network", "power", "plasmalogin", "flatpak", "avahi", "tss", "uuidd",
];

pub fn check_username(name: &str) -> Result<()> {
    let ok = name.len() <= 31
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if !ok {
        bail!("The username must start with a small letter and use only small letters, numbers, - and _.");
    }
    // Users and groups of the system that is about to be installed. A clash would
    // otherwise only show up after the disk was erased.
    let taken = ["passwd", "group"].iter().any(|f| {
        let text = std::fs::read_to_string(format!("/run/saphirre/core/etc/{f}")).unwrap_or_default();
        text.lines().any(|l| l.split(':').next() == Some(name))
    });
    if taken || RESERVED.contains(&name) || name.starts_with("systemd-") {
        bail!("The system already uses the name \"{name}\". Pick another username.");
    }
    Ok(())
}

pub fn check_hostname(name: &str) -> Result<()> {
    let ok = !name.is_empty()
        && name.len() <= 63
        && !name.starts_with('-')
        && !name.ends_with('-')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !ok {
        bail!("The computer name can use only letters, numbers and -, and can't start or end with -.");
    }
    Ok(())
}

/// Values that end up in config files must not be able to add lines or fields.
fn check_plain(what: &str, value: &str, extra: &str) -> Result<()> {
    if value.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c)) {
        return Ok(());
    }
    bail!("Unexpected character in {what}: {value:?}")
}

impl Config {
    pub fn check(&self) -> Result<()> {
        check_username(&self.username)?;
        check_hostname(&self.hostname)?;
        if self.password.is_empty() {
            bail!("Choose a password.");
        }
        for (what, secret) in [("password", Some(&self.password)), ("disk password", self.encryption.as_ref())] {
            if secret.is_some_and(|s| s.chars().any(|c| c.is_control())) {
                bail!("The {what} can't contain line breaks or control characters.");
            }
        }
        if self.encryption.as_ref().is_some_and(|p| p.len() < 8) {
            bail!("The disk password needs at least 8 characters.");
        }
        if self.full_name.chars().any(|c| c.is_control() || c == ':' || c == ',') {
            bail!("Your name can't contain a colon, a comma or line breaks.");
        }
        check_plain("the language", &self.locale, "_.@-")?;
        check_plain("the keyboard layout", &self.layout, "_-")?;
        check_plain("the keyboard variant", &self.variant, "_-")?;
        check_plain("the time zone", &self.timezone, "/_+-")?;
        for d in std::iter::once(&self.disk).chain(self.manual.iter().flat_map(|m| [&m.root, &m.esp])) {
            if !d.starts_with("/dev/") {
                bail!("Not a disk: {d}");
            }
            check_plain("the disk name", d, "/_-")?;
        }
        for b in &self.bundles {
            check_plain("the bundle name", b, "-")?;
        }
        if self.extra_cmdline.chars().any(char::is_control) {
            bail!("Unexpected character in the kernel options.");
        }
        match (self.mode, &self.manual) {
            (Mode::Manual, None) => bail!("Pick the partitions to use."),
            (Mode::Manual, Some(m)) if m.root == m.esp => {
                bail!("The system and boot partitions must be different.")
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn sample() -> Config {
        serde_json::from_str(
            r#"{"disk":"/dev/vda","disk_id":"x","mode":"erase","locale":"en_US.UTF-8","layout":"us",
                "timezone":"America/New_York","username":"sam","password":"pw","hostname":"gem"}"#,
        )
        .unwrap()
    }

    #[test]
    fn sample_is_valid() {
        sample().check().unwrap();
    }

    #[test]
    fn bad_usernames() {
        for n in ["", "Sam", "1sam", "sam:0", "root", "live", "a b", "systemd-x", &"a".repeat(32)] {
            assert!(check_username(n).is_err(), "{n}");
        }
        check_username("sam-2_x").unwrap();
    }

    #[test]
    fn values_cannot_inject_lines() {
        let breakers: [fn(&mut Config); 7] = [
            |c| c.locale = "en_US.UTF-8\nX=1".into(),
            |c| c.timezone = "../../etc/shadow\n".into(),
            |c| c.password = "a\nroot:b".into(),
            |c| c.full_name = "a:0:0".into(),
            |c| c.disk = "/dev/vda; rm".into(),
            |c| c.hostname = "a.b c".into(),
            |c| c.extra_cmdline = "a\nb".into(),
        ];
        for b in breakers {
            let mut c = sample();
            b(&mut c);
            assert!(c.check().is_err(), "{c:?}");
        }
    }

    #[test]
    fn short_disk_password_is_refused() {
        let mut c = sample();
        c.encryption = Some("short".into());
        assert!(c.check().is_err());
    }
}
