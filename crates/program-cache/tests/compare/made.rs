// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Programs, menus, lists and kinds of files that nobody would write like this
use super::*;

const KINDS: [&str; 14] = ["text/plain", "text/x-a", "text/x-b", "application/x-c", "application/x-d", "application/octet-stream", "inode/directory", "x-content/e", "text/x-alias", "application/x-Large", "x-scheme-handler/http", "x-scheme-handler/Odd", "nobody/knows", ""];
const CATEGORIES: [&str; 6] = ["Game", "Office", "Qt", "X-Own", "a b", "\u{e4}"];
const IDS: [&str; 15] = ["a.desktop", "b.desktop", "c.desktop", "deep-a.desktop", "deep-b.desktop", "deep-down-c.desktop", "org.kde.d.desktop", "\u{e4}.desktop", "link.desktop", "gone.desktop", "@/more/applications/a.desktop", "@/home/x.desktop", "a", "A.desktop", ""];
const FILES: [&str; 14] = ["a.desktop", "b.desktop", "c.desktop", "deep/a.desktop", "deep/b.desktop", "deep/down/c.desktop", "deep-a.desktop", "org.kde.d.desktop", "\u{e4}.desktop", "a b.desktop", ".hidden.desktop", "notes.txt", "deep/.desktop", "A.desktop"];
const MENUS: [&str; 6] = ["Games", "Office", "Cards", "a b", "\u{e4}", ".Hidden"];
const LANGUAGES: [&str; 9] = ["C.UTF-8", "de_DE.UTF-8", "de_AT.UTF-8", "en_US.UTF-8", "en_GB.UTF-8", "fr_FR.UTF-8", "pt_BR.UTF-8", "zh_TW.UTF-8", "ru_RU"];
const TEXTS: [&str; 16] = ["One", "Two words", "", "\u{e4}\u{f6}\u{1f600}", "a;b\\;c;", "\\sx\\t\\n\\\\y\\q", " around ", "\"quoted\"", "~/x", "$HOME", "100%", "[x]", "#x", "a=b", ";;", "\u{fc}\u{0}"];

fn some<T: Clone>(r: &mut Random, of: &[T], most: u64) -> Vec<T> { (0..r.below(most + 1)).map(|_| r.one(of)).collect() }

fn list(r: &mut Random, of: &[&str], most: u64) -> String {
    let end = r.one(&["", ";", ";", ";", ";;"]);
    some(r, of, most).join(r.one(&[";", ";", ";", "; ", ","])) + end
}

fn yes(r: &mut Random) -> &'static str { r.one(&["true", "true", "false", "1", "0", "True", "yes", "", "no", " true "]) }

/// The entry of a program
fn entry(r: &mut Random) -> Vec<u8> {
    let mut lines: Vec<String> = Vec::new();
    if r.below(10) == 0 {
        lines.push(r.one(&["# a comment", "Name=before", "", "nonsense"]).into());
    }
    lines.push(r.one(&["[Desktop Entry]", "[Desktop Entry]", "[Desktop Entry]", "[Desktop Entry]", "[Desktop Entry]", "[Desktop Entry]", "[KDE Desktop Entry]", "[Desktop Entry", "[Desktop Entry][$i]"]).into());
    if r.below(12) > 0 {
        lines.push(format!("Type={}", r.one(&["Application", "Application", "Application", "Application", "Application", "Application", "Service", "Link", "Directory", "", "application"])));
    }
    if r.below(12) > 0 {
        lines.push(format!("Name={}", r.one(&TEXTS)));
    }
    let keys = ["GenericName", "Comment", "Icon", "Path", "TerminalOptions", "X-Own", "X-DocPath", "Encoding", "Version", "StartupWMClass", "X-KDE-Username", "Name[de]", "Name[de_AT]", "Name[x]", "GenericName[de]", "GenericName[en_GB]", "Comment[fr]", "Icon[de]", "Keywords[de]", "X-Own[de]", "x-own", " Spaces ", "X-Own[$e]", "Exec[$e]", "Icon[$i]", "X-Deleted[$d]", "InitialPreference", "StartupNotify", "ServiceTypes", "X-KDE-Library", "\u{e4}"];
    for _ in 0..r.below(9) {
        lines.push(format!("{}={}", r.one(&keys), r.one(&TEXTS)));
    }
    for _ in 0..r.below(8) {
        lines.push(match r.below(18) {
            0 | 1 => format!("Exec={}", r.one(&["a %U", "env A=b x %f", "", "sh -c \"echo x\""])),
            2 => format!("TryExec={}", r.one(&["sh", "/bin/sh", "gone", "/gone", "", " sh ", "../bin/sh", "/etc/passwd"])),
            3 | 4 => format!("Categories={}", list(r, &CATEGORIES, 4)),
            5..=8 => format!("MimeType={}", list(r, &KINDS, 4)),
            9 => format!("Keywords={}", list(r, &TEXTS, 3)),
            10 => format!("{}={}", r.one(&["NoDisplay", "Hidden", "Terminal", "DBusActivatable", "X-KDE-SubstituteUID"]), yes(r)),
            11 | 12 => format!("{}={}", r.one(&["OnlyShowIn", "NotShowIn"]), list(r, &["KDE", "GNOME", "kde", "X", ""], 3)),
            13 => format!("X-Flatpak-RenamedFrom={}", list(r, &TEXTS, 3)),
            14 => format!("Actions={}", list(r, &["one", "two", "_SEPARATOR_", "gone", "", "a b"], 5)),
            15 => format!("Implements={}", list(r, &["org.a", "org.b", "org.c", ""], 4)),
            16 => format!("X-KDE-AuthorizeAction={}", r.one(&["shell_access", "a,b", "", "a b", "b"])),
            _ => format!("{}={}", r.one(&["X-KDE-OnlyShowOnQtPlatforms", "X-KDE-NotShowOnQtPlatforms"]), list(r, &["offscreen", "wayland"], 2)),
        });
    }
    let first = lines.iter().position(|l| l.starts_with("[Desk")).unwrap_or_default() + 1;
    for n in (first + 1..lines.len()).rev() {
        lines.swap(n, first + r.below((n - first + 1) as u64) as usize);
    }
    for group in some(r, &["Desktop Action one", "Desktop Action two", "Desktop Action a b", "org.a", "org.b", "Else", "Desktop Entry"], 5) {
        lines.push(format!("[{group}]"));
        for _ in 0..r.below(6) {
            let key = r.one(&["Name", "Name", "Exec", "Exec", "Icon", "NoDisplay", "Name[de]", "X-Own", "Supports", "Supports"]);
            lines.push(format!("{key}={}", if key == "NoDisplay" { yes(r).into() } else { r.one(&TEXTS).to_owned() }));
        }
    }
    let end = r.one(&["\n", "\n", "\n", "\n", "\n", "\r\n"]);
    broken(r, lines.join(end).into_bytes())
}

/// Now and then something is missing, or isn't text at all.
fn broken(r: &mut Random, mut bytes: Vec<u8>) -> Vec<u8> {
    if r.below(3) > 0 {
        bytes.push(b'\n');
    }
    if r.below(20) == 0 && !bytes.is_empty() {
        let at = r.below(bytes.len() as u64) as usize;
        match r.below(3) {
            0 => bytes.truncate(at),
            1 => bytes[at] = r.one(&[0xff, 0, b'\n', b'[', b'=']),
            _ => _ = bytes.remove(at),
        }
    }
    bytes
}

fn program(r: &mut Random) -> What {
    match r.below(40) {
        0 => What::Link(r.one(&["a.desktop", "gone", "@/home/x.desktop", "link.desktop"]).into()),
        1 => What::Text(Vec::new()),
        2 => What::Locked,
        _ => What::Text(entry(r)),
    }
}

/// What a menu file says about its folders
fn condition(r: &mut Random, depth: u64) -> String {
    let inside = |r: &mut Random| (0..r.below(4)).map(|_| condition(r, depth + 1)).collect::<String>();
    match r.below(if depth > 3 { 6 } else { 10 }) {
        0..=2 => format!("<Category>{}</Category>\n", r.one(&CATEGORIES)),
        3 | 4 => format!("<Filename>{}</Filename>\n", r.one(&IDS)),
        5 => "<All/>\n".into(),
        6 | 7 => format!("<And>\n{}</And>\n", inside(r)),
        8 => format!("<Or>\n{}</Or>\n", inside(r)),
        _ => format!("<Not>\n{}</Not>\n", inside(r)),
    }
}

fn layout(r: &mut Random, name: &str) -> String {
    let marks = |r: &mut Random| (0..r.below(3)).map(|_| format!(" {}=\"{}\"", r.one(&["show_empty", "inline", "inline_header", "inline_alias", "inline_limit"]), r.one(&["true", "false", "4", " 7 ", "-1", "x", ""]))).collect::<String>();
    let mut out = format!("<{name}{}>\n", marks(r));
    for _ in 0..r.below(5) {
        out += &match r.below(5) {
            0 => format!("<Filename>{}</Filename>\n", r.one(&IDS)),
            1 | 2 => format!("<Menuname{}>{}</Menuname>\n", marks(r), r.one(&MENUS)),
            3 => "<Separator/>\n".into(),
            _ => format!("<Merge type=\"{}\"/>\n", r.one(&["files", "menus", "all", "x"])),
        };
    }
    out + &format!("</{name}>\n")
}

/// `merges` is what the file may take in: nothing that would come back to it, as KDE's never ends then.
fn menu(r: &mut Random, name: &str, depth: u64, merges: &[&str]) -> String {
    let mut out = String::from("<Menu>\n");
    if r.below(20) > 0 {
        out += &format!("<Name>{name}</Name>\n");
    }
    if depth == 0 && r.below(12) > 0 {
        out += "<DefaultAppDirs/>\n<DefaultDirectoryDirs/>\n";
    }
    for _ in 0..r.below(9) {
        out += &match r.below(29) {
            0..=5 if depth < 4 => {
                let name = r.one(&MENUS);
                menu(r, name, depth + 1, merges)
            }
            0..=9 => format!("<Include>\n{}</Include>\n", (0..r.below(4)).map(|_| condition(r, 0)).collect::<String>()),
            10 | 11 => format!("<Exclude>\n{}</Exclude>\n", (0..r.below(3)).map(|_| condition(r, 0)).collect::<String>()),
            12 | 13 => format!("<Directory>{}</Directory>\n", r.one(&["a.directory", "b.directory", "gone.directory", "@/more/desktop-directories/b.directory", "/gone", ""])),
            14 => format!("<{}/>\n", r.one(&["Deleted", "NotDeleted", "OnlyUnallocated", "NotOnlyUnallocated", "Unknown"])),
            15 | 16 => {
                let name = r.one(&["DefaultLayout", "Layout"]);
                layout(r, name)
            }
            17 => format!("<AppDir>{}</AppDir>\n", r.one(&["@/more/applications", "@/more/applications/", "@/home/apps", "apps", "/gone", "../menus/apps", "@/data/applications/deep"])),
            18 => format!("<LegacyDir{}>{}</LegacyDir>\n", r.one(&["", " prefix=\"old-\"", " prefix=\"\""]), r.one(&["@/home/old", "@/home/old/deep", "@/home/apps", "/gone", "old", "@/more/applications", "@/more/applications/deep", "@/data/applications"])),
            19 => format!("<DirectoryDir>{}</DirectoryDir>\n", r.one(&["@/more/desktop-directories", "/gone", "dirs", "@/home/apps"])),
            20 => {
                let path = |r: &mut Random| r.one(&["Games", "Office", "Games/Cards", "a b/Cards", "Cards", "/Games", "New", "New/Deep", "Games/", "", "Office/New"]);
                format!("<Move>\n{}</Move>\n", (0..r.below(3) + 1).map(|_| format!("<Old>{}</Old>\n<New>{}</New>\n", path(r), path(r))).collect::<String>())
            }
            21 | 22 if !merges.is_empty() => format!("<MergeFile{}>{}</MergeFile>\n", r.one(&["", "", "", " type=\"path\"", " type=\"x\""]), r.one(merges)),
            23 if merges.contains(&"parent") => "<MergeFile type=\"parent\">x</MergeFile>\n".into(),
            24 if merges.contains(&"parent") => r.one(&["<DefaultMergeDirs/>\n", "<MergeDir>more-merged</MergeDir>\n", "<MergeDir>@/system/menus/more-merged</MergeDir>\n", "<MergeDir>/gone</MergeDir>\n"]).into(),
            25 => r.one(&["<!-- a comment -->\n", "text\n", "&amp;\n", "<![CDATA[x]]>\n", "<Name>Again</Name>\n", "<?a b?>\n", "&#228;"]).into(),
            26 => "<DefaultAppDirs/>\n".into(),
            // Two that are there, each with things of its own. By chance, that is rare.
            27 if depth < 3 => {
                let mut one = |name: &str| menu(r, name, depth + 1, merges).replacen("</Name>\n", &format!("</Name>\n<Directory>{}.directory</Directory>\n{}", if name == "Games" { "a" } else { "b" }, layout(r, "Layout")), 1);
                format!("{}{}<Move>\n<Old>Games</Old>\n<New>Office</New>\n</Move>\n", one("Games"), one("Office"))
            }
            _ => "<Include>\n<All/>\n</Include>\n".into(),
        };
    }
    out + "</Menu>\n"
}

fn menu_file(r: &mut Random, merges: &[&str]) -> What {
    let head = r.one(&["", "<?xml version=\"1.0\"?>\n", "<!DOCTYPE Menu PUBLIC \"-//freedesktop//DTD Menu 1.0//EN\"\n \"http://www.freedesktop.org/standards/menu-spec/menu-1.0.dtd\">\n", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\" ?>\n", "\u{feff}"]);
    // Ours leaves these to KDE's program.
    let head = if r.below(40) == 0 { "<!DOCTYPE Menu [<!ENTITY own \"Own\">]>\n" } else { head };
    let all = head.to_owned() + &menu(r, "Applications", 0, merges);
    What::Text(broken(r, all.into_bytes()))
}

fn kinds(r: &mut Random, file: &str) -> What {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<mime-info xmlns=\"http://www.freedesktop.org/standards/shared-mime-info\">\n");
    let all: Vec<_> = KINDS.iter().filter(|k| !k.starts_with("nobody") && !k.is_empty() && !k.contains("alias")).collect();
    for kind in all {
        if file == "freedesktop.org" && ["text/plain", "application/octet-stream"].contains(kind) || r.below(if kind.starts_with("x-s") { 12 } else { 2 }) == 0 {
            out += &format!("<mime-type type=\"{kind}\">\n<comment>x</comment>\n");
            for _ in 0..r.below(3) {
                let other = r.one(&KINDS[..13]);
                out += &format!("<sub-class-of type=\"{other}\"/>\n");
            }
            if r.below(5) == 0 {
                out += "<alias type=\"text/x-alias\"/>\n";
            }
            out += "</mime-type>\n";
        }
    }
    What::Text((out + "</mime-info>\n").into())
}

fn associations(r: &mut Random) -> What {
    let mut lines = Vec::new();
    for _ in 0..r.below(5) + 1 {
        lines.push(r.one(&["[Default Applications]", "[Default Applications]", "[Added Associations]", "[Added Associations]", "[Removed Associations]", "[Removed Associations]", "[Added KDE Service Associations]", "[Removed KDE Service Associations]", "[Else]", ""]).to_owned());
        for _ in 0..r.below(5) {
            lines.push(format!("{}={}", r.one(&KINDS), list(r, &IDS, 4)));
        }
    }
    What::Text(broken(r, lines.join("\n").into_bytes()))
}

/// As many programs and kinds as there are when a table gets more room, and a few more or less. All others have too few for that.
fn many(r: &mut Random) -> Case {
    let count = r.one(&[64, 64, 128, 128, 1024]) - 1 + r.below(4);
    let mut case = Case { variables: vec![("LD_PRELOAD", ORDER.into()), ("LANG", r.one(&LANGUAGES).into())], ..Case::default() };
    case.files.push(("much/mime/packages/freedesktop.org.xml".into(), kinds(r, "freedesktop.org")));
    case.files.push(("system/menus/applications.menu".into(), What::Text("<Menu><Name>A</Name><DefaultAppDirs/><Include><All/></Include><Menu><Name>b</Name><Include><Category>B</Category></Include></Menu></Menu>".into())));
    for n in 0..count {
        let text = format!("[Desktop Entry]\nType=Application\nName=n{n}\nExec=n{n}\nMimeType=x-scheme-handler/n{n};\nCategories={};\n", r.one(&["B", "B", "B", "C"]));
        case.files.push((format!("more/applications/n{n}.desktop"), What::Text(text.into())));
    }
    case
}

pub fn make(r: &mut Random) -> Case {
    if r.below(25) == 0 {
        return many(r);
    }
    let mut case = Case::default();
    let mut add = |name: String, what: What| case.files.push((name, what));
    for file in ["freedesktop.org", "more"] {
        let folder = r.one(&["much", "much", "more", "data"]);
        add(format!("{folder}/mime/packages/{file}.xml"), kinds(r, file));
    }
    for _ in 0..r.below(14) {
        let (folder, file) = (r.one(&["data", "more", "more", "much"]), r.one(&FILES));
        add(format!("{folder}/applications/{file}"), program(r));
    }
    for (folder, files) in [("home/apps", FILES), ("home/old", FILES), ("system/menus/apps", FILES)] {
        if r.below(4) == 0 {
            for _ in 0..r.below(5) {
                add(format!("{folder}/{}", r.one(&files)), program(r));
            }
        }
    }
    for _ in 0..r.below(3) {
        add(r.one(&["home/x.desktop", "home/old/.directory", "home/old/deep/.directory", "more/applications/Games/.directory", "data/applications/Games/.directory"]).into(), program(r));
    }
    for _ in 0..r.below(4) {
        let mut text = entry(r);
        text = String::from_utf8_lossy(&text).replace("Type=Application", "X-KDE-SuppressGenericNames=a,b\nX-KDE-BaseGroup=base").into_bytes();
        add(format!("{}/desktop-directories/{}.directory", r.one(&["data", "more"]), r.one(&["a", "b"])), What::Text(text));
    }
    if r.below(20) == 0 {
        add(format!("{}/applications/link", r.one(&["data", "more"])), What::Link(r.one(&["deep", "@/home/apps", ".", ".."]).into()));
    }
    // The files further down the list never take in those above them.
    if r.below(8) > 0 {
        let folder = r.one(&["system", "system", "config"]);
        let prefix = r.one(&["", "", "own-"]);
        add(format!("{folder}/menus/{prefix}applications.menu"), menu_file(r, &["parent", "b.menu", "deep/c.menu", "@/system/menus/b.menu", "gone.menu", "/gone.menu"]));
        for (name, merges) in [("b.menu", &["deep/c.menu"] as &[&str]), ("deep/c.menu", &["d.menu", "../e.menu"]), ("deep/d.menu", &[]), ("e.menu", &[]), ("applications-merged/x.menu", &["../b.menu"]), ("applications-merged/B.menu", &[]), ("more-merged/y.menu", &[])] {
            if r.below(3) == 0 {
                add(format!("{}/menus/{name}", r.one(&["system", "system", "config"])), menu_file(r, merges));
            }
        }
        if folder == "config" && r.below(2) == 0 {
            add(format!("system/menus/{prefix}applications.menu"), menu_file(r, &["b.menu"]));
        }
    }
    for _ in 0..r.below(4) {
        let folder = r.one(&["config", "config", "system", "data/applications", "more/applications"]);
        add(format!("{folder}/{}mimeapps.list", r.one(&["", "", "", "kde-", "gnome-"])), associations(r));
    }
    if r.below(6) == 0 {
        let rules = some(r, &["shell_access=false", "a=false", "b=true", "user/root=false", "user/One=false"], 4).join("\n");
        add(r.one(&["system/kdeglobals", "config/kdeglobals", "config/kbuildsycoca6rc"]).into(), What::Text(format!("[KDE Action Restrictions]\n{rules}\n").into()));
    }
    if r.below(10) == 0 {
        add("more/kservices6/update_ksycoca".into(), What::Text(Vec::new()));
    }
    // For KDE's program, also where ours starts it
    case.variables.push(("LD_PRELOAD", ORDER.into()));
    case.variables.push(("LANG", r.one(&LANGUAGES).into()));
    if r.below(5) == 0 {
        case.variables.push(("LANGUAGE", r.one(&["de", "fr:de", "en_US", "de_AT:de"]).into()));
    }
    if r.below(3) > 0 {
        case.variables.push(("XDG_CURRENT_DESKTOP", r.one(&["KDE", "KDE", "GNOME", "X:KDE", "", ":"]).into()));
    }
    if r.below(3) == 0 {
        case.variables.push(("XDG_MENU_PREFIX", r.one(&["own-", "own-", "gone-"]).into()));
    }
    match r.below(30) {
        0 => case.arguments.push("--menutest".into()),
        1 => {
            case.arguments.push("--testmode".into());
            // The user's files are somewhere else then.
            if r.below(3) > 0 {
                for (name, _) in &mut case.files {
                    *name = name.replacen("config/", "home/.qttest/config/", usize::from(name.starts_with("config/"))).replacen("data/", "home/.qttest/share/", usize::from(name.starts_with("data/")));
                }
            }
        }
        2 | 3 => case.arguments.extend(["--track".into(), r.one(&IDS).into()]),
        4 => case.variables.push(("KDESYCOCA", "@/cache/own/file".into())),
        5 => case.variables.push(("XDG_DATA_DIRS", r.one(&["", "relative:@/more", "@/more/:@//much:@/more", "@/gone", "@/more/../much"]).into())),
        _ => {}
    }
    case
}
