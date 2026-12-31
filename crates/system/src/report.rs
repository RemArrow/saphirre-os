//! Takes private things out of a text that someone is going to show to strangers: who they are, where they are, and what
//! their devices and files are called. Rather too much than too little.
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Words that are followed by something private, whatever that looks like.
const LABELS: &[&str] = &["ssid", "serialnumber", "serial number", "serial", "by-id/", "by-label/", "password", "psk"];
/// What looks like the end of a mail address, but is the kind of a systemd unit.
const UNITS: &[&str] = &["automount", "device", "mount", "path", "scope", "service", "slice", "socket", "swap", "target", "timer"];

/// What to put in place of a known name, such as `<user>` for the name of the account.
pub struct Cleaner {
    names: Vec<(String, String)>,
}

impl Cleaner {
    pub fn new(names: impl IntoIterator<Item = (String, &'static str)>) -> Cleaner {
        let mut names: Vec<_> = names.into_iter().filter(|(name, _)| !name.trim().is_empty()).map(|(name, kind)| (name.to_lowercase(), format!("<{kind}>"))).collect();
        // The longest first, so that nothing remains of names that contain others.
        names.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
        Cleaner { names }
    }

    pub fn clean(&self, text: &str) -> String { text.split_inclusive('\n').map(|line| self.line(line)).collect() }

    fn line(&self, line: &str) -> String {
        let mut out = String::with_capacity(line.len());
        let mut rest = line;
        while let Some(first) = rest.chars().next() {
            let fresh = !out.ends_with(|c: char| c.is_alphanumeric());
            let found = if fresh { address(rest).or_else(|| self.known(rest)) } else { None };
            if let Some((len, instead)) = found {
                out.push_str(&instead);
                rest = &rest[len..];
                // Names of files say a lot. Those of settings are the same for everybody.
                if instead == "<user>" {
                    rest = hide_file(&mut out, rest);
                }
                continue;
            }
            if let Some((label, value)) = fresh.then(|| labelled(rest)).flatten() {
                out.push_str(&rest[..label]);
                out.push_str("<hidden>");
                rest = &rest[label + value..];
                continue;
            }
            out.push(first);
            rest = &rest[first.len_utf8()..];
        }
        out
    }

    fn known(&self, text: &str) -> Option<(usize, String)> {
        self.names.iter().find_map(|(name, instead)| {
            // Character by character, because small and capital letters can differ in length.
            let mut chars = text.char_indices();
            let mut wanted = name.chars().peekable();
            while wanted.peek().is_some() {
                let (_, c) = chars.next()?;
                for small in c.to_lowercase() {
                    if wanted.next() != Some(small) {
                        return None;
                    }
                }
            }
            let end = chars.next().map_or(text.len(), |(at, _)| at);
            (!text[end..].starts_with(char::is_alphanumeric)).then(|| (end, instead.clone()))
        })
    }
}

/// After the name of the account in a path: replaces what follows by `<file>`, if that is the name of somebody's file.
/// Such a name can have any sign in it, so it only ends where a message surely goes on.
fn hide_file<'a>(out: &mut String, mut rest: &'a str) -> &'a str {
    let home = out.ends_with("/home/<user>");
    if !(home || out.ends_with("/media/<user>")) || !rest.starts_with('/') {
        return rest;
    }
    // What was thrown away is in a hidden folder, but is as private as before.
    const TRASH: &str = "/.local/share/Trash";
    if home && rest.strip_prefix(TRASH).is_some_and(|after| after.starts_with('/')) {
        out.push_str(TRASH);
        rest = &rest[TRASH.len()..];
    } else if home && rest.starts_with("/.") {
        return rest;
    }
    // The quote that opened the path, if one did.
    let before = &out[..out.rfind(if home { "/home/<user>" } else { "/run/media/<user>" }).unwrap_or(0)];
    let before = before.strip_suffix("file://").unwrap_or(before);
    let quote = before.chars().next_back().filter(|c| ['\'', '"'].contains(c));
    let line = rest.trim_end_matches(['\r', '\n']);
    // The last such quote, because the name itself can have some.
    let end = quote.and_then(|quote| line.rfind(quote)).or_else(|| line.find(": ")).unwrap_or(line.len());
    out.push_str("/<file>");
    &rest[end..]
}

/// Leaves out lines that say the same as an earlier one, apart from times and other numbers, and says how many there were.
/// Of what remains, takes the last lines.
pub fn without_repeats(text: &str, limit: usize) -> String {
    let mut seen: Vec<(String, &str, usize)> = Vec::new();
    for line in text.lines() {
        let message = line.strip_prefix('[').and_then(|line| line.split_once("] ")).map_or(line, |(_, message)| message);
        let same: String = message.split_whitespace().map(|word| word.replace(|c: char| c.is_ascii_digit(), "") + " ").collect();
        match seen.iter_mut().find(|(other, ..)| *other == same) {
            Some((.., count)) => *count += 1,
            None => seen.push((same, line, 1)),
        }
    }
    let first = seen.len().saturating_sub(limit);
    let lines = seen.into_iter().skip(first).map(|(_, line, count)| if count > 1 { format!("{line} ({count} times)") } else { line.into() });
    lines.collect::<Vec<_>>().join("\n")
}

/// The length of a label with the signs after it, and the length of what it announces.
fn labelled(text: &str) -> Option<(usize, usize)> {
    let label = LABELS.iter().find(|label| text.get(..label.len()).is_some_and(|start| start.eq_ignore_ascii_case(label)))?;
    let after = &text[label.len()..];
    let signs = after.len() - after.trim_start_matches([' ', ':', '=']).len();
    let value = &after[signs..];
    // "Serial controller" and "password check" announce nothing.
    if !after[..signs].contains([':', '=']) && !label.ends_with('/') && !value.starts_with(['"', '\'']) {
        return None;
    }
    let quote = value.chars().next().filter(|c| ['"', '\''].contains(c));
    let len = match quote {
        Some(quote) => value[1..].find(quote).map_or(value.trim_end().len(), |end| end + 2),
        None => value.find([' ', '\t', '\n', ',', ';', ')']).unwrap_or(value.len()),
    };
    (len > 0).then_some((label.len() + signs, len))
}

/// Addresses and long numbers that belong to one device or person.
fn address(text: &str) -> Option<(usize, String)> {
    let run = |allowed: fn(char) -> bool| text.find(|c| !allowed(c)).unwrap_or(text.len());
    let ends = |len: usize| !text[len..].starts_with(char::is_alphanumeric);
    let found = |len: usize, name: &str| Some((len, format!("<{name}>")));

    // Interface names such as enx001122334455 contain the address of the device.
    let prefix = if text.starts_with("enx") || text.starts_with("wlx") { 3 } else { 0 };
    if prefix > 0 && text[prefix..].len() >= 12 && text.as_bytes()[3..15].iter().all(u8::is_ascii_hexdigit) && ends(15) {
        return Some((15, format!("{}<address>", &text[..3])));
    }

    let hex = run(|c| c.is_ascii_hexdigit());
    if hex >= 32 && ends(hex) {
        return found(hex, "id");
    }
    if hex == 2 && is_mac(text.as_bytes()) && ends(17) {
        return found(17, "address");
    }
    if hex == 8 && is_uuid(text.as_bytes()) && ends(36) {
        return found(36, "id");
    }

    let public = |ip: IpAddr| !ip.is_loopback() && !ip.is_unspecified();
    let len = text[..run(|c| c.is_ascii_hexdigit() || c == ':' || c == '.')].trim_end_matches('.').len();
    // A single colon at the end belongs to the sentence.
    for len in [len, len.saturating_sub(1)] {
        if text[..len].matches(':').count() >= 2 && ends(len) && text[..len].parse::<Ipv6Addr>().is_ok_and(|ip| public(ip.into())) {
            return found(len, "address");
        }
    }
    let len = text[..run(|c| c.is_ascii_digit() || c == '.')].trim_end_matches('.').len();
    // With a dash or a letter after it, it is a version.
    if ends(len) && !text[len..].starts_with(['-', '+', '_']) && text[..len].parse::<Ipv4Addr>().is_ok_and(|ip| public(ip.into())) {
        return found(len, "address");
    }

    let local = run(|c| c.is_alphanumeric() || "._%+-".contains(c));
    let host = text[local..].strip_prefix('@')?;
    let host = host[..host.find(|c: char| !(c.is_alphanumeric() || c == '.' || c == '-')).unwrap_or(host.len())].trim_end_matches('.');
    let (_, last) = host.rsplit_once('.')?;
    (local > 0 && last.len() > 1 && last.chars().all(char::is_alphabetic) && !UNITS.contains(&last)).then(|| (local + 1 + host.len(), "<mail address>".into()))
}

/// Six pairs with the same sign between them.
fn is_mac(text: &[u8]) -> bool {
    text.len() >= 17
        && b":-_".contains(&text[2])
        && (0..17).all(|i| if i % 3 == 2 { text[i] == text[2] } else { text[i].is_ascii_hexdigit() })
}

fn is_uuid(text: &[u8]) -> bool {
    text.len() >= 36 && (0..36).all(|i| if [8, 13, 18, 23].contains(&i) { text[i] == b'-' } else { text[i].is_ascii_hexdigit() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(text: &str) -> String {
        let names = [("sam", "user"), ("Sam Lee", "name"), ("sams-pc", "computer"), ("Ünal WLAN", "network"), ("", "user")];
        Cleaner::new(names.map(|(name, kind)| (name.to_string(), kind))).clean(text)
    }

    #[test]
    fn names() {
        assert_eq!(clean("sam logged in on Sams-PC as SAM LEE\nsample samba\n"), "<user> logged in on <computer> as <name>\nsample samba\n");
        assert_eq!(clean("joined ünal wlan, not Ünal WLANs"), "joined <network>, not Ünal WLANs");
        assert_eq!(clean("user_sam (sam)"), "user_<user> (<user>)");
    }

    #[test]
    fn files_at_home() {
        assert_eq!(clean("open /home/sam/Documents/My taxes.pdf: no such file"), "open /home/<user>/<file>: no such file");
        assert_eq!(clean("'/home/sam/a b' /home/sam/.config/kwinrc /home/sam"), "'/home/<user>/<file>' /home/<user>/.config/kwinrc /home/<user>");
    }

    #[test]
    fn whole_file_names_go() {
        for (text, expected) in [
            ("open /home/sam/Sam's divorce.pdf: denied", "open /home/<user>/<file>: denied"),
            ("open '/home/sam/Sam's divorce.pdf': denied", "open '/home/<user>/<file>': denied"),
            ("open \"/home/sam/a \"secret\" plan\" failed", "open \"/home/<user>/<file>\" failed"),
            ("read /home/sam/Letters, private (old) draft.odt", "read /home/<user>/<file>"),
            ("/home/sam/.local/share/Trash/files/divorce.pdf: gone", "/home/<user>/.local/share/Trash/<file>: gone"),
            ("mount /run/media/sam/Tax stick/2025.ods: bad", "mount /run/media/<user>/<file>: bad"),
        ] {
            assert_eq!(clean(text), expected);
        }
    }

    #[test]
    fn addresses() {
        for (text, expected) in [
            ("from 192.168.1.20:443, 10.0.0.1.", "from <address>:443, <address>."),
            ("at fe80::1a2b:3c4d%wlan0 or 2001:db8::1: refused", "at <address>%wlan0 or <address>: refused"),
            ("auth with 00:1a:2B:3c:4d:5e (dev_00_1A_2B_3C_4D_5E)", "auth with <address> (dev_<address>)"),
            ("enx001a2b3c4d5e: link", "enx<address>: link"),
            ("root=UUID=0a1b2c3d-1234-5678-9abc-0123456789ab rw", "root=UUID=<id> rw"),
            ("machine 0123456789abcdef0123456789abcdef", "machine <id>"),
            ("mail sam.lee@example.org now", "mail <mail address> now"),
        ] {
            assert_eq!(clean(text), expected);
        }
    }

    #[test]
    fn what_is_useful_stays() {
        for text in [
            "0000:01:00.0 VGA compatible controller [0300]: NVIDIA Corporation [10de:2684] (rev a1)",
            "15:01:15 kernel 7.3.8-zen1-1-zen, KWin::Facet::load failed at 0xdeadbeef",
            "qt6-base 6.12.1.1-2 and mesa 1:26.3.2-1",
            "listening on 127.0.0.1:631 and [::1]:631 and 0.0.0.0",
            "getty@tty1.service and user@1000.service and dbus-:1.2-org.kde.a@0.service failed",
            "serialized the session, serial",
            "Serial controller [0700], password check failed",
            "/usr/lib/libfoo.so.1.2.3.4_x",
            "",
        ] {
            assert_eq!(clean(text), text);
        }
    }

    #[test]
    fn repeats() {
        let text = "[ 1.5] app[12]: no 7\n[ 2.5] kernel: bad\n[22.5] app[345]: no 8\n[23.0] app[345]: yes\n[24.0] app[345]: no 9";
        assert_eq!(without_repeats(text, 9), "[ 1.5] app[12]: no 7 (3 times)\n[ 2.5] kernel: bad\n[23.0] app[345]: yes");
        assert_eq!(without_repeats(text, 1), "[23.0] app[345]: yes");
        assert_eq!(without_repeats("", 9), "");
    }

    #[test]
    fn labels() {
        assert_eq!(clean("usb 1-2: SerialNumber: 4C530001, done"), "usb 1-2: SerialNumber: <hidden>, done");
        assert_eq!(clean("trying ssid='My home' and SSID=\"Other one\""), "trying ssid=<hidden> and SSID=<hidden>");
        assert_eq!(clean("/dev/disk/by-id/nvme-Samsung_980_S64D is slow"), "/dev/disk/by-id/<hidden> is slow");
        assert_eq!(clean("ssid 'open"), "ssid <hidden>");
    }
}
