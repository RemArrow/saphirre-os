// SPDX-FileCopyrightText: 2007, 2008, 2010 Andreas Hartmetz <ahartmetz@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! Certificates of servers that the user accepts although something is wrong with them, or never accepts.
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::Timestamp;
use md5::{Digest, Md5};
use saphirre_kde::base64;
use saphirre_kde::config::Config;
use zbus::{fdo, interface};

pub const PATH: &str = "/modules/kssld";
pub const NAME: &str = "org.kde.kssld6";
const FILE: &str = "ksslcertificatemanager";
const PEM: &str = "CertificatePEM";
const UNTIL: &str = "ExpireUTC ";
const NEVER: &str = "Reject";

/// The names in the file, and Qt's numbers
const ERRORS: [(&str, i32); 22] = [
    ("NoError", 0), ("UnknownError", -1), ("InvalidCertificateAuthority", 14), ("InvalidCertificate", 3), ("CertificateSignatureFailed", 4),
    ("SelfSignedCertificate", 9), ("RevokedCertificate", 13), ("InvalidCertificatePurpose", 16), ("RejectedCertificate", 18), ("UntrustedCertificate", 17),
    ("ExpiredCertificate", 6), ("HostNameMismatch", 22), ("UnableToGetLocalIssuerCertificate", 11), ("InvalidNotBeforeField", 7), ("InvalidNotAfterField", 8),
    ("CertificateNotYetValid", 5), ("SubjectIssuerMismatch", 19), ("AuthorityIssuerSerialNumberMismatch", 20), ("SelfSignedCertificateInChain", 10),
    ("UnableToVerifyFirstCertificate", 12), ("UnableToDecryptCertificateSignature", 2), ("UnableToGetIssuerCertificate", 1),
];

type Certificate = (Vec<u8>,);
/// For which certificate and server, whether it's never accepted, until when that counts, and what may be wrong with it
type Rule = (Certificate, String, bool, String, Vec<(i32,)>);

fn group(certificate: &[u8]) -> String { Md5::digest(certificate).iter().map(|b| format!("{b:02x}")).collect() }

fn pem(certificate: &[u8]) -> String {
    let text = base64::encode(certificate);
    let lines: Vec<_> = text.as_bytes().chunks(64).map(String::from_utf8_lossy).collect();
    format!("-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n", lines.join("\n"))
}

fn from_pem(text: &str) -> Vec<u8> { base64::decode(&text.lines().filter(|l| !l.starts_with('-')).collect::<String>()) }

/// Whatever its name says, a time without an offset is one of this computer.
fn time(text: &str) -> Option<Timestamp> {
    text.parse().ok().or_else(|| Some(text.parse::<DateTime>().ok()?.to_zoned(TimeZone::system()).ok()?.timestamp()))
}

/// As Qt writes it
fn plain(text: &str) -> String {
    if text.parse::<Timestamp>().is_ok() {
        return text.into();
    }
    text.parse::<DateTime>().map_or_else(|_| String::new(), |t| t.strftime("%Y-%m-%dT%H:%M:%S").to_string())
}

/// The server itself, and then everything that a rule for all in a domain can say. There are none for "*.tld".
fn names(host: &str) -> Vec<String> {
    let parts: Vec<_> = host.split('.').collect();
    if parts.iter().any(|p| p.is_empty()) {
        return Vec::new();
    }
    let domains = (1..parts.len().saturating_sub(1)).map(|i| format!("*.{}", parts[i..].join(".")));
    std::iter::once(host.to_owned()).chain(domains).collect()
}

/// What a line says, if it still counts
fn read(line: &[String], now: Timestamp) -> Option<(bool, String, Vec<(i32,)>)> {
    let (until, what) = line.split_first()?;
    let until = until.strip_prefix(UNTIL)?;
    if what.is_empty() || time(until)? < now {
        return None;
    }
    let is_rejected = what.iter().any(|w| w == NEVER);
    let mut errors = Vec::new();
    for error in what.iter().filter_map(|w| ERRORS.iter().find(|(name, _)| name == w)).map(|(_, number)| (*number,)) {
        if !is_rejected && !errors.contains(&error) {
            errors.push(error);
        }
    }
    Some((is_rejected, plain(until), errors))
}

/// Without the last server, the rest makes no sense either.
fn forget(all: &mut Config, group: &str, host: &str) {
    all.delete(group, host);
    if all.keys(group).iter().all(|k| k == PEM) {
        all.delete(group, PEM);
    }
}

fn file() -> Config { Config::without_globals(FILE) }

async fn save(all: Config) -> fdo::Result<()> { all.saved().await.map_err(|e| fdo::Error::IOError(format!("{e:#}"))) }

/// Those whose time is over go away.
pub async fn tidy() -> anyhow::Result<()> {
    let (mut all, now) = (file(), Timestamp::now());
    for group in all.groups() {
        for host in all.keys(&group).into_iter().filter(|k| k != PEM) {
            if read(&all.get(&group, &host, Vec::new()), now).is_none() {
                forget(&mut all, &group, &host);
            }
        }
    }
    all.saved().await
}

pub struct Rules;

#[interface(name = "org.kde.KSSLD")]
impl Rules {
    #[zbus(name = "setRule")]
    async fn set_rule(&self, rule: Rule) -> fdo::Result<()> {
        let ((certificate,), host, is_rejected, until, errors) = rule;
        if host.is_empty() || host == PEM {
            return Ok(());
        }
        let mut line = vec![format!("{UNTIL}{}", plain(&until))];
        if is_rejected {
            line.push(NEVER.into());
        } else {
            line.extend(errors.iter().filter_map(|(e,)| ERRORS.iter().find(|(_, number)| number == e)).map(|(name, _)| (*name).into()));
        }
        let (mut all, group) = (file(), group(&certificate));
        // Two certificates can have the same number if somebody wants that.
        if all.text(&group, PEM).is_some_and(|old| from_pem(&old) != certificate) {
            return Err(fdo::Error::AccessDenied("another certificate has this number".into()));
        }
        all.set(&group, PEM, &pem(&certificate));
        all.set(&group, &host, &line);
        save(all).await
    }

    #[zbus(name = "clearRule__rule")]
    async fn clear_rule(&self, rule: Rule) -> fdo::Result<()> { self.clear(rule.0, rule.1).await }

    #[zbus(name = "clearRule__certHost")]
    async fn clear(&self, certificate: Certificate, host_name: String) -> fdo::Result<()> {
        if host_name == PEM {
            return Ok(());
        }
        let mut all = file();
        forget(&mut all, &group(&certificate.0), &host_name);
        save(all).await
    }

    #[zbus(name = "rule")]
    async fn rule(&self, certificate: Certificate, host_name: String) -> (Rule,) {
        let (mut all, group) = (file(), group(&certificate.0));
        let is_same = all.text(&group, PEM).is_some_and(|old| from_pem(&old) == certificate.0);
        let found = names(&host_name).into_iter().find(|n| n != PEM && all.text(&group, n).is_some());
        let mut answer = (certificate, host_name, false, String::new(), Vec::new());
        if let Some(name) = found.filter(|_| is_same) {
            if let Some((is_rejected, until, errors)) = read(&all.get(&group, &name, Vec::new()), Timestamp::now()) {
                (answer.2, answer.3, answer.4) = (is_rejected, until, errors);
            } else {
                forget(&mut all, &group, &name);
                if let Err(e) = save(all).await {
                    eprintln!("an old exception for a certificate stays: {e}");
                }
            }
        }
        (answer,)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domains() {
        assert_eq!(names("a.b.site.tld"), ["a.b.site.tld", "*.b.site.tld", "*.site.tld"]);
        assert_eq!(names("site.tld"), ["site.tld"]);
        assert_eq!(names("host"), ["host"]);
        assert!(["", ".a", "a.", "a..b"].iter().all(|h| names(h).is_empty()));
    }

    #[test]
    fn lines() {
        let now = "2026-12-26T12:00:00Z".parse().unwrap();
        let line = |l: &[&str]| read(&l.iter().map(|s| (*s).into()).collect::<Vec<String>>(), now);
        assert_eq!(line(&["ExpireUTC 2030-01-01T00:00:00Z", "HostNameMismatch", "Strange", "ExpiredCertificate", "HostNameMismatch"]), Some((false, "2030-01-01T00:00:00Z".into(), vec![(22,), (6,)])));
        assert_eq!(line(&["ExpireUTC 2030-01-01", "HostNameMismatch", "Reject"]), Some((true, "2030-01-01T00:00:00".into(), vec![])));
        for bad in [&["ExpireUTC 2020-01-01T00:00:00", "Reject"][..], &["ExpireUTC 2030-01-01T00:00:00"], &["Reject"], &["ExpireUTC never", "Reject"], &["ExpireUTC ", "Reject"], &[]] {
            assert_eq!(line(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn certificates() {
        let one: Vec<u8> = (0..100).collect();
        assert!(pem(&one).lines().all(|l| l.len() <= 64));
        assert_eq!(from_pem(&pem(&one)), one);
        assert_eq!(group(b""), "d41d8cd98f00b204e9800998ecf8427e");
    }
}
