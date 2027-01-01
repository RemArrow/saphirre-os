// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Broken files in XML, read by Qt and by ours. Of a broken menu, KDE's takes what comes before the mistake, so it matters
//! where that ends.
use super::xml::{End, Node, Tree, What};
use super::*;

const PARTS: [&[u8]; 80] = [
    b"<a>", b"</a>", b"<a>", b"</a>", b"<b>", b"</b>", b"<b/>", b"<c x='1' y=\"2\">", b"</c >", b"<c x='1' x='2'/>", b"<a x = 'a&amp;b\n\tc'>", b"<a x='<'/>", b"<a x=1/>", b"<a x/>", b"<a\nx='1'/>", b"<a x='1'y='2'/>", b"text", b" ", b"\n", b"\r\n", b"\r", b"\t",
    b"&amp;", b"&lt;", b"&gt;&quot;&apos;", b"&#65;", b"&#x41;", b"&#0;", b"&#xfffe;", b"&#99999999999;", b"&#x;", b"&x;", b"&y;", b"&", b"]]>", b"]", b"]]", b"<![CDATA[", b"<![CDATA[ x < ]]>", b"<!--", b"-->", b"<!-- - -->", b"--", b"<?", b"?>", b"<?x y?>", b"<?xml version='1.0'?>",
    b"<!DOCTYPE a>", b"\0", b"\x01", b"\xff", b"\xc3\xa4", b"\xc3", b"\xef\xbf\xbe", b"\xef\xbb\xbf", b"\x7f", b"<", b">", b"\xf0\x9f\x98\x80", b"x\xc2\x85y", b"<\xc3\xa4:b/>", b"<x:y z:w='1'/>",
    b"<a:/>", b"<:a/>", b"<a:b:c/>", b"<b a:='1'/>", b"<b :a='1'/>", b"<b x:y:z='1'/>", b"<a:1/>", b"<?a:b c?>", b"<a:b>x</a:b>", b"<a:-/>", b"<b \xc3\xa4='\xc3\xa4'/>", b"<b xmlns='x' xmlns:y='z'/>",
    b"<b x='&x;'/>", b"&a:b;", b"<a$b/>", b"<b x^y='1'/>", b"<a / >", b"</a x>",
];
const BEFORE: [&[u8]; 19] = [
    b"", b"", b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n", b"<?xml version='1.0' encoding='iso-8859-1' standalone='yes'?>", b"<?xml version='1.1'?>", b"<?xml version='1.0' encoding='gone'?>", b"<?xml?>", b" ", b"\xef\xbb\xbf", b"<!DOCTYPE a PUBLIC \"x\" 'y'>\n", b"<!DOCTYPE a [<!ENTITY x 'y&amp;'><!ENTITY y \"&x;&x;\">]>",
    b"<!DOCTYPE a SYSTEM 'x' [\n<!-- c --><!ELEMENT a (b)*><!ATTLIST a x CDATA #IMPLIED>\n]>", b"<!-- c -->", b"<?x y?>\n",
    b"<?xml version='1.0' standalone='yes'?><!DOCTYPE a SYSTEM 'x'>", b"<?xml version='1.0' encoding='UTF-8' ?>",
    b"<!DOCTYPE a PUBLIC '\xc3\xa4' 'x'>", b"<!DOCTYPE a:b>", b"<?xml version='1.0' encoding='utf-8x'?>",
];

/// Mostly right, with something odd somewhere
fn document(r: &mut Random) -> Vec<u8> {
    fn inside(r: &mut Random, depth: usize, out: &mut Vec<u8>) {
        for _ in 0..r.below(4) {
            let name = r.one(&["a", "b", "c"]);
            match r.below(4) {
                0 if depth < 5 => {
                    out.extend(format!("<{name}>").bytes());
                    inside(r, depth + 1, out);
                    out.extend(format!("</{name}>").bytes());
                }
                1 => out.extend([b"x", b" ", b"\n", b"<b/>" as &[u8]][r.below(4) as usize]),
                _ => out.extend(PARTS[r.below(PARTS.len() as u64) as usize]),
            }
        }
    }
    let mut out = if r.below(3) == 0 { BEFORE[r.below(BEFORE.len() as u64) as usize].to_vec() } else { Vec::new() };
    out.extend(b"<a>");
    if r.below(6) == 0 {
        // Qt reads files in pieces.
        out.extend("text ".repeat(r.below(120) as usize).bytes());
    } else if r.below(30) == 0 {
        let what = r.one(&["text ", "<b/>", "<c x='1'>y</c>\n"]);
        out.extend(what.repeat((8170 + r.below(40) as usize) * (1 + r.below(2) as usize) / what.len()).bytes());
        out.extend("<b/>  "[r.below(7) as usize..].bytes());
    }
    inside(r, 0, &mut out);
    out.extend(b"</a>");
    match r.below(8) {
        0 => out.truncate(r.below(out.len() as u64) as usize),
        1 => {
            let end = if r.below(3) == 0 { 60.min(out.len()) } else { out.len() };
            let at = r.below(end as u64) as usize;
            out[at] = [0xff, 0, b'\n', b'<', b'>', b'&', b'\'', b'/'][r.below(8) as usize];
        }
        2 => out.extend(PARTS[r.below(PARTS.len() as u64) as usize]),
        _ => {}
    }
    out
}

fn show(tree: &Tree, node: Node, out: &mut String) {
    let text = |s: &str| s.bytes().map(|b| format!("{b:02x}")).collect::<String>();
    for n in tree.all(node) {
        match tree.what(n) {
            What::Element(name, marks) => {
                let mut all: Vec<_> = marks.iter().map(|(k, v)| format!(" {}={}", text(k), text(v))).collect();
                all.sort();
                *out += &format!("<{}{}>", text(name), all.concat());
                show(tree, n, out);
                *out += "</>";
            }
            What::Text(t) => *out += &format!("'{}'", text(t)),
            What::Other => {}
        }
    }
}

#[test]
#[ignore = "needs Qt"]
fn same_trees() -> Result<()> {
    let (stage, mut r, mut bad, mut good, mut foreign) = (Stage::new()?, Random(seed() * 31 + 7), 0, 0, 0);
    build(include_str!("trees.cpp"), "/tmp/trees", "$(pkg-config --cflags Qt6Xml) -lQt6Xml");
    for _ in 0..200 {
        let documents: Vec<_> = (0..200).map(|_| document(&mut r)).collect();
        let files: Vec<_> = (0..documents.len()).map(|n| stage.world.folder.join(format!("{n}.xml"))).collect();
        files.iter().zip(&documents).try_for_each(|(f, d)| fs::write(f, d))?;
        let out = Command::new("/tmp/trees").args(&files).output()?;
        ensure!(out.status.success(), "{}", out.status);
        let theirs = String::from_utf8(out.stdout)?;
        ensure!(theirs.lines().count() == documents.len());
        for (document, theirs) in documents.iter().zip(theirs.lines()) {
            let mut tree = Tree::default();
            let (top, end) = tree.read(document);
            if end == End::Foreign {
                // KDE's program reads them.
                foreign += 1;
                continue;
            }
            let mut mine = String::from(if end == End::Good { "good " } else { "bad " });
            show(&tree, top, &mut mine);
            good += usize::from(end == End::Good);
            if mine != theirs {
                bad += 1;
                if bad < 40 {
                    println!("{}\n  Qt:   {theirs}\n  ours: {mine}", document.escape_ascii());
                }
            }
        }
    }
    println!("40000 files: {bad} differ, {good} are good, and {foreign} are left to KDE's");
    ensure!(bad == 0 && good > 5000 && foreign < 8000);
    Ok(())
}
