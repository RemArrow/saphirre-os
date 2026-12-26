// SPDX-FileCopyrightText: 2012-2019 Jan Grulich <jgrulich@redhat.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: (LGPL-2.1-only OR LGPL-3.0-only) AND GPL-3.0-or-later

//! Which passwords the settings of a network have, and which ones it needs.
use saphirre_kde::bus::{self, Properties};
use std::collections::{BTreeMap, HashMap};
use zbus::zvariant::{OwnedValue, Value};

/// The settings of a network, in parts
pub type Settings = BTreeMap<String, Properties>;
pub type Words = BTreeMap<String, String>;

pub const VPN: &str = "vpn";
pub const WIREGUARD: &str = "wireguard";
pub const WIFI: &str = "802-11-wireless";
pub const WIFI_SECURITY: &str = "802-11-wireless-security";
pub const COMPANY: &str = "802-1x";
const PEERS: &str = "peers";
const PRIVATE: &str = "private-key";
const SHARED: &str = "preshared-key";
const PUBLIC: &str = "public-key";
/// How several passwords of a VPN are kept in one text
const ALL: &str = "VpnSecrets";
const BETWEEN: &str = "%SEP%";

pub const OURS: u32 = 1;
pub const NOT_SAVED: u32 = 2;
pub const NOT_NEEDED: u32 = 4;

/// All that can be secret in one part
fn keys(part: &str) -> &'static [&'static str] {
    match part {
        WIFI_SECURITY => &["wep-key0", "wep-key1", "wep-key2", "wep-key3", "psk", "leap-password"],
        COMPANY => &["password", "password-raw", "private-key-password", "phase2-private-key-password", "pin"],
        "gsm" => &["password", "pin"],
        "cdma" | "pppoe" | "adsl" => &["password"],
        "macsec" => &["mka-cak"],
        _ => &[],
    }
}

pub fn text(value: &Value) -> String {
    match value {
        Value::Str(t) => t.as_str().into(),
        // Some passwords are only bytes.
        Value::Array(_) => value.try_clone().ok().and_then(|v| Vec::<u8>::try_from(v).ok()).map(|b| String::from_utf8_lossy(&b).into()).unwrap_or_default(),
        _ => String::new(),
    }
}

pub fn copy(all: &Properties) -> Properties { all.iter().filter_map(|(k, v)| Some((k.clone(), v.try_clone().ok()?))).collect() }

/// The settings or the passwords of a VPN
pub fn words(vpn: &Properties, key: &str) -> Words {
    vpn.get(key).and_then(|v| HashMap::<String, String>::try_from(v.try_clone().ok()?).ok()).unwrap_or_default().into_iter().collect()
}

fn peers(wireguard: &Properties) -> Vec<Properties> {
    let all = wireguard.get(PEERS).and_then(|v| v.try_clone().ok()).and_then(|v| Vec::<HashMap<String, OwnedValue>>::try_from(v).ok());
    all.unwrap_or_default().into_iter().map(|p| p.into_iter().collect()).collect()
}

fn owned(value: Value<'_>) -> Option<OwnedValue> { value.try_into_owned().ok() }

fn put(all: &mut Properties, key: &str, value: Value<'_>) { all.extend(owned(value).map(|v| (key.to_owned(), v))); }

pub fn vpn(secrets: &Words) -> Properties {
    let mut all = Properties::new();
    put(&mut all, "secrets", Value::from(secrets.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect::<HashMap<_, _>>()));
    all
}

/// Only what is secret in it
pub fn secrets(part: &str, settings: &Properties) -> Properties {
    match part {
        VPN => {
            let words = words(settings, "secrets");
            if words.is_empty() { Properties::new() } else { vpn(&words) }
        }
        WIREGUARD => {
            let mut all = Properties::new();
            let key = bus::text(settings, PRIVATE);
            if !key.is_empty() {
                put(&mut all, PRIVATE, key.into());
            }
            let peers: Vec<HashMap<_, _>> = peers(settings).iter().filter(|p| p.contains_key(PUBLIC) && p.contains_key(SHARED)).map(|p| {
                [PUBLIC, SHARED].map(|k| (k, Value::from(bus::text(p, k)))).into()
            }).collect();
            if !peers.is_empty() {
                put(&mut all, PEERS, peers.into());
            }
            all
        }
        _ => {
            let mut all = copy(settings);
            all.retain(|k, v| keys(part).contains(&&**k) && !text(v).is_empty());
            all
        }
    }
}

/// The same as texts, for the wallet
pub fn to_words(part: &str, settings: &Properties) -> Words {
    let secrets = secrets(part, settings);
    match part {
        VPN => {
            let words = words(&secrets, "secrets");
            // Without any password, there is nothing to keep.
            if words.is_empty() { Words::new() } else { Words::from([(ALL.into(), words.into_iter().flat_map(|(k, v)| [k, v]).collect::<Vec<_>>().join(BETWEEN))]) }
        }
        WIREGUARD => {
            let key = secrets.get(PRIVATE).map(|k| (PRIVATE.into(), text(k)));
            key.into_iter().chain(peers(&secrets).iter().map(|p| (format!("{PEERS}.{}.{SHARED}", bus::text(p, PUBLIC)), bus::text(p, SHARED)))).collect()
        }
        _ => secrets.iter().map(|(k, v)| (k.clone(), text(v))).collect(),
    }
}

/// Puts back what the wallet has.
pub fn add_words(part: &str, settings: &mut Properties, words: &Words) {
    match part {
        VPN => {
            let mut all = self::words(settings, "secrets");
            let parts: Vec<_> = words.get(ALL).map(|t| t.split(BETWEEN).collect()).unwrap_or_default();
            let (pairs, rest) = parts.as_chunks::<2>();
            if rest.is_empty() {
                all.extend(pairs.iter().map(|[k, v]| ((*k).to_owned(), (*v).to_owned())));
            }
            settings.extend(vpn(&all));
        }
        WIREGUARD => {
            if let Some(key) = words.get(PRIVATE) {
                put(settings, PRIVATE, key.as_str().into());
            }
            let mut all = peers(settings);
            for peer in &mut all {
                if let Some(key) = words.get(&format!("{PEERS}.{}.{SHARED}", bus::text(peer, PUBLIC))) {
                    put(peer, SHARED, key.as_str().into());
                }
            }
            if !all.is_empty() {
                let all: Vec<HashMap<String, Value>> = all.into_iter().map(|p| p.into_iter().map(|(k, v)| (k, v.into())).collect()).collect();
                put(settings, PEERS, all.into());
            }
        }
        _ => {
            for (key, value) in words.iter().filter(|(k, _)| keys(part).contains(&&***k)) {
                put(settings, key, if key == "password-raw" { value.clone().into_bytes().into() } else { value.as_str().into() });
            }
        }
    }
}

/// How a password is kept
fn flags(settings: &Properties, key: &str) -> u32 {
    // There are four of them, but only one choice.
    let key = if key.starts_with("wep-key") { "wep-key" } else { key };
    bus::number(settings, &format!("{key}-flags")) as u32
}

/// The wallet is the only place for it.
pub fn is_ours(settings: &Properties, key: &str) -> bool { flags(settings, key) & OURS != 0 }

pub fn can_be_secret(part: &str) -> bool { [VPN, WIREGUARD].contains(&part) || !keys(part).is_empty() }

pub fn is_kept(settings: &Properties, key: &str) -> bool { flags(settings, key) & (NOT_SAVED | NOT_NEEDED) == 0 }

/// What a network can't do without. If `again`, what it has is wrong.
pub fn needed(part: &str, settings: &Properties, again: bool) -> Vec<&'static str> {
    let is_needed = |key: &str| flags(settings, key) & NOT_NEEDED == 0 && (again || settings.get(key).is_none_or(|v| text(v).is_empty()));
    let is = |key: &str, one: &str| bus::text(settings, key) == one;
    match part {
        WIFI_SECURITY => match &*bus::text(settings, "key-mgmt") {
            "none" if flags(settings, "wep-key") & NOT_NEEDED == 0 => {
                let keys = &keys(part)[..4];
                keys.get(bus::number(settings, "wep-tx-keyidx") as usize).filter(|k| again || bus::text(settings, k).is_empty()).copied().into_iter().collect()
            }
            "wpa-none" | "wpa-psk" | "sae" if is_needed("psk") => vec!["psk"],
            "ieee8021x" if is("auth-alg", "leap") && is_needed("leap-password") => vec!["leap-password"],
            _ => Vec::new(),
        },
        COMPANY => {
            let methods = bus::list::<String>(settings, "eap");
            let has = |all: &[&str]| methods.iter().any(|m| all.contains(&&**m));
            let mut all = match () {
                () if has(&["tls"]) && is_needed("private-key-password") => vec!["private-key-password"],
                () if has(&["ttls", "peap", "leap", "fast", "pwd"]) && is_needed("password") => vec!["password", "password-raw"],
                () if has(&["sim"]) && is_needed("pin") => vec!["pin"],
                () => Vec::new(),
            };
            if (is("phase2-auth", "tls") || is("phase2-autheap", "tls")) && is_needed("phase2-private-key-password") {
                all.push("phase2-private-key-password");
            }
            all
        }
        "gsm" => ["password", "pin"].into_iter().filter(|k| is_needed(k)).collect(),
        "cdma" if bus::text(settings, "username").is_empty() => Vec::new(),
        "cdma" | "pppoe" | "adsl" => ["password"].into_iter().filter(|k| is_needed(k)).collect(),
        _ => Vec::new(),
    }
}

/// What a password can be, as a regular expression
pub fn pattern(part: &str, settings: &Properties) -> &'static str {
    match (part, &*bus::text(settings, "key-mgmt"), bus::number(settings, "wep-key-type") as u32) {
        (WIFI_SECURITY, "wpa-psk", _) => r"[\s\S]{8,63}|[0-9a-fA-F]{64}",
        (WIFI_SECURITY, "none", 1) => r"[0-9a-fA-F]{10}|[0-9a-fA-F]{26}|[ -~]{5}|[ -~]{13}",
        (WIFI_SECURITY, "none", _) => r"[\s\S]{1,64}",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part<const N: usize>(all: [(&str, Value<'static>); N]) -> Properties { all.into_iter().map(|(k, v)| (k.into(), owned(v).unwrap())).collect() }

    #[test]
    fn wifi_needs_one() {
        let wpa = |more: Option<(&'static str, Value<'static>)>| {
            let mut all = part([("key-mgmt", "wpa-psk".into())]);
            all.extend(more.map(|(k, v)| (k.into(), owned(v).unwrap())));
            all
        };
        assert_eq!(needed(WIFI_SECURITY, &wpa(None), false), ["psk"]);
        assert_eq!(needed(WIFI_SECURITY, &wpa(Some(("psk", "12345678".into()))), false), [""; 0]);
        assert_eq!(needed(WIFI_SECURITY, &wpa(Some(("psk", "12345678".into()))), true), ["psk"]);
        assert_eq!(needed(WIFI_SECURITY, &wpa(Some(("psk-flags", NOT_NEEDED.into()))), true), [""; 0]);
        let wep = part([("key-mgmt", "none".into()), ("wep-tx-keyidx", 2u32.into()), ("wep-key0", "abcde".into())]);
        assert_eq!(needed(WIFI_SECURITY, &wep, false), ["wep-key2"]);
        assert_eq!(needed(WIFI_SECURITY, &part([("key-mgmt", "owe".into())]), true), [""; 0]);
        let company = part([("eap", vec!["peap"].into()), ("phase2-autheap", "tls".into())]);
        assert_eq!(needed(COMPANY, &company, false), ["password", "password-raw", "phase2-private-key-password"]);
    }

    #[test]
    fn there_and_back() {
        let peer = |key: &'static str, more: bool| {
            let mut all = HashMap::from([(PUBLIC, Value::from(key)), ("endpoint", "a:1".into())]);
            all.extend(more.then_some((SHARED, "s.1=".into())));
            all
        };
        let all = [
            (WIFI_SECURITY, part([("psk", "ä %SEP% ".into()), ("key-mgmt", "sae".into()), ("leap-password", "".into())])),
            (COMPANY, part([("password-raw", b"xyz".to_vec().into()), ("pin", "1234".into()), ("identity", "me".into())])),
            (VPN, part([("data", HashMap::from([("a", "b")]).into()), ("secrets", HashMap::from([("password", "p"), ("x", "")]).into())])),
            (WIREGUARD, part([(PRIVATE, "k=".into()), (PEERS, vec![peer("A.b=", true), peer("C=", false)].into())])),
        ];
        for (name, settings) in &all {
            let (secrets, words) = (secrets(name, settings), to_words(name, settings));
            assert!(!words.is_empty(), "{name}");
            let mut rest = copy(settings);
            rest.retain(|k, _| !secrets.contains_key(k) || k == PEERS);
            add_words(name, &mut rest, &words);
            assert_eq!(super::secrets(name, &rest), secrets, "{name}");
        }
        assert_eq!(to_words(VPN, &all[2].1), Words::from([(ALL.into(), "password%SEP%p%SEP%x%SEP%".into())]));
        assert_eq!(to_words(WIREGUARD, &all[3].1).keys().collect::<Vec<_>>(), ["peers.A.b=.preshared-key", PRIVATE]);
        assert!(to_words(VPN, &part([("data", HashMap::from([("a", "b")]).into())])).is_empty() && to_words("ipv4", &all[0].1).is_empty());
    }
}
