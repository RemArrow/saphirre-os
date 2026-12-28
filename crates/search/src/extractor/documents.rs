// SPDX-FileCopyrightText: 2012-2013 Vishesh Handa <me@vhanda.in>
// SPDX-FileCopyrightText: 2012 Jörg Ehrichsmann <joerg.ehrichsmann@gmx.de>
// SPDX-FileCopyrightText: 2016 Christoph Cullmann <cullmann@kde.org>
// SPDX-FileCopyrightText: 2018-2025 Stefan Brüns <stefan.bruens@rwth-aachen.de>
// SPDX-FileCopyrightText: 2023 Yuri Chornoivan <yurchor@ukr.net>
// SPDX-FileCopyrightText: 2025 Joshua Goins <josh@redstrate.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Documents that are XML, alone or several of them in a ZIP: those of LibreOffice, of Office, books in FictionBook,
//! drawings, and what Krita says about its pictures
use super::dates;
use super::found::{Found, Stop, kind, property, whole};
use super::xml::{Element, Event, Node, Reader, Tree};
use super::zip::Zip;

type Read<T> = Result<T, Stop>;

const DUBLIN: [&str; 2] = ["http://purl.org/dc/elements/1.1/", "http://purl.org/dc/terms/"];
const OFFICE: &str = "urn:oasis:names:tc:opendocument:xmlns:office:1.0";
const META: &str = "urn:oasis:names:tc:opendocument:xmlns:meta:1.0";
const SVG: &str = "http://www.w3.org/2000/svg";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const CREATIVE: &str = "http://creativecommons.org/ns#";
const CORE: &str = "http://schemas.openxmlformats.org/package/2006/metadata/core-properties";
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const CORE_PART: &str = "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties";
/// The strict way, and the one that everybody uses
const MORE_PARTS: [&str; 2] = ["http://purl.oclc.org/ooxml/officeDocument/relationships/extendedProperties", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties"];

/// What many kinds of documents say about themselves in the same way
fn dublin(name: &str) -> Option<u32> {
    Some(match name {
        "description" => property::DESCRIPTION,
        "subject" => property::SUBJECT,
        "title" => property::TITLE,
        "creator" => property::AUTHOR,
        "language" => property::LANGUAGE,
        _ => return None,
    })
}

fn about(found: &mut Found, tree: &Tree) -> Read<()> {
    for element in tree.elements().filter(|e| DUBLIN.contains(&e.name().space)) {
        let text = element.text();
        if text.is_empty() {
            continue;
        }
        if let Some(property) = dublin(element.name().local) {
            found.say(property, text)?;
        } else if element.name().local == "created" {
            found.add(property::CREATED, dates::of_document(&text)?)?;
        }
    }
    Ok(())
}

// ---- LibreOffice

fn open_about(found: &mut Found, xml: &[u8], root: &str) -> Read<()> {
    let tree = Tree::read(xml)?;
    let meta = Some(&tree).filter(|t| t.is(OFFICE, root)).and_then(|t| t.elements().find(|e| e.is(OFFICE, "meta")));
    for element in meta.into_iter().flat_map(Tree::elements) {
        let (name, text) = (element.name(), || element.text());
        if name.space == DUBLIN[0] {
            if let Some(property) = dublin(name.local) {
                found.say(property, text())?;
            }
        } else if name.space == META {
            match name.local {
                "document-statistic" => {
                    for (name, property) in [("page-count", property::PAGES), ("word-count", property::WORDS)] {
                        if let Some(count) = element.attribute(META, name).and_then(whole) {
                            found.count(property, count)?;
                        }
                    }
                }
                "keyword" => found.say(property::KEYWORDS, text())?,
                "generator" => found.say(property::PROGRAM, text())?,
                "creation-date" => found.add(property::CREATED, dates::of_document(&text())?)?,
                _ => {}
            }
        }
    }
    Ok(())
}

fn open_text(found: &mut Found, xml: &[u8]) -> Read<()> {
    let mut reader = Reader::new(xml)?;
    let mut is_inside = false;
    while let Some(event) = reader.next()? {
        match event {
            Event::Start(Element { name, .. }) if name.space == OFFICE && name.local == "body" => is_inside = true,
            Event::End(name) if is_inside && name.space == OFFICE && name.local == "body" => break,
            Event::Text(text) if is_inside && !text.is_blank() => found.text(&text.text)?,
            _ => {}
        }
    }
    reader.finish()
}

/// What such a document is, besides a document
fn open_kind(found: &mut Found, kind: &str) {
    found.kind(kind::DOCUMENT);
    let name = kind.rsplit('.').next().unwrap_or_default();
    match name.split('-').next().unwrap_or_default() {
        "presentation" => found.kind(kind::PRESENTATION),
        "spreadsheet" => found.kind(kind::SPREADSHEET),
        "graphics" => found.kind(kind::IMAGE),
        _ => {}
    }
}

/// The kinds that we know all about
pub fn is_open(kind: &str) -> bool {
    let name = kind.strip_prefix("application/vnd.oasis.opendocument.").unwrap_or_default();
    let (group, rest) = name.split_once('-').unwrap_or((name, ""));
    matches!((group, rest), ("text" | "presentation" | "spreadsheet" | "graphics", "" | "template" | "flat-xml") | ("text", "master" | "master-template"))
}

/// Everything in one XML
pub fn open_flat(xml: &[u8], kind: &str) -> Read<Found> {
    let mut found = Found::default();
    open_kind(&mut found, kind);
    open_about(&mut found, xml, "document")?;
    open_text(&mut found, xml)?;
    Ok(found)
}

pub fn open_document(zip: &Zip, kind: &str) -> Read<Found> {
    let mut found = Found::default();
    open_kind(&mut found, kind);
    open_about(&mut found, &zip.read("meta.xml")?.ok_or(Stop::Theirs)?, "document-meta")?;
    open_text(&mut found, &zip.read("content.xml")?.ok_or(Stop::Theirs)?)?;
    Ok(found)
}

// ---- Office

/// All text in elements whose name begins like that. So `w:t` is also all of a table, `w:tbl`, in one piece.
fn tagged_text(found: &mut Found, xml: &[u8], tag: &str) -> Read<()> {
    let mut reader = Reader::new(xml)?;
    while let Some(event) = reader.next()? {
        if let Event::Start(element) = event && element.name.full.starts_with(tag) {
            found.text(&reader.text(true)?)?;
        }
    }
    Ok(())
}

/// Where a part of the document is, which has such a relation to the whole
fn target(relations: &Tree, kinds: &[&str], usual: &str) -> Read<String> {
    let find = |kind: &&str| relations.elements().find(|e| e.is(PACKAGE, "Relationship") && e.attribute("", "Type") == Some(kind));
    let Some(relation) = kinds.iter().find_map(find) else { return Ok(usual.into()) };
    let target = relation.attribute("", "Target").unwrap_or_default();
    let path = target.strip_prefix('/').unwrap_or(target);
    if path.is_empty() || path.ends_with('/') || path.split('/').any(|p| matches!(p, "" | "." | "..")) { Err(Stop::Theirs) } else { Ok(path.into()) }
}

pub fn office_document(zip: &Zip) -> Read<Found> {
    let mut found = Found::default();
    let relations = zip.read("_rels/.rels")?.ok_or(Stop::Theirs)?;
    let relations = Tree::read(&relations)?;
    if relations.name().local != "Relationships" || relations.elements().any(|e| e.element.attributes.iter().any(|(n, _)| !n.space.is_empty())) {
        return Err(Stop::Theirs);
    }
    if let Some(core) = zip.read(&target(&relations, &[CORE_PART], "docProps/core.xml")?)? {
        let tree = Tree::read(&core)?;
        if tree.name().space == CORE {
            about(&mut found, &tree)?;
        }
        let keywords = tree.first("keywords").filter(|e| e.name().space == CORE);
        for node in keywords.into_iter().flat_map(|k| &k.inside) {
            let text = match node {
                Node::Element(e) if e.name().local == "value" => e.text(),
                Node::Element(_) => continue,
                Node::Text(text) => text.text.to_string(),
            };
            if !text.is_empty() {
                found.say(property::KEYWORDS, text)?;
            }
        }
    }
    if let Some(more) = zip.read(&target(&relations, &MORE_PARTS, "docProps/app.xml")?)? {
        for element in Tree::read(&more)?.elements() {
            let property = match element.name().local {
                "Pages" | "Slides" => property::PAGES,
                "Words" => property::WORDS,
                "Lines" => property::LINES,
                "Application" => property::PROGRAM,
                _ => continue,
            };
            let text = element.text();
            if property == property::PROGRAM {
                if !text.is_empty() {
                    found.say(property, text)?;
                }
            } else if let Some(count) = whole(&text) {
                found.count(property, count)?;
            }
        }
    }
    if zip.names().any(|n| matches!(n, "word" | "xl" | "ppt" | "ppt/slides")) {
        return Err(Stop::Theirs);
    }
    found.kind(kind::DOCUMENT);
    if zip.has_folder("word") {
        if let Some(text) = zip.read("word/document.xml")? {
            tagged_text(&mut found, &text, "w:t")?;
        }
    } else if zip.has_folder("xl") {
        found.kind(kind::SPREADSHEET);
        if let Some(text) = zip.read("xl/sharedStrings.xml")? {
            tagged_text(&mut found, &text, "t")?;
        }
    } else if zip.has_folder("ppt") {
        found.kind(kind::PRESENTATION);
        let mut slides: Vec<&str> = zip.names().filter_map(|n| n.strip_prefix("ppt/slides/")).filter(|n| !n.is_empty() && !n.contains('/')).collect();
        // As Qt sorts them, so the tenth comes before the second.
        slides.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        for slide in slides {
            tagged_text(&mut found, &zip.read(&format!("ppt/slides/{slide}"))?.ok_or(Stop::Theirs)?, "a:t")?;
        }
    }
    Ok(found)
}

// ---- FictionBook

pub fn book(xml: &[u8]) -> Read<Found> {
    let mut found = Found::default();
    found.kind(kind::DOCUMENT);
    let mut reader = Reader::new(xml)?;
    // Which of these we are in. KDE's looks only at the names, wherever they are.
    let (mut book, mut description, mut title, mut document, mut publish, mut body, mut author) = (false, false, false, false, false, false, false);
    let mut names: [String; 4] = Default::default();
    while let Some(event) = reader.next()? {
        let (name, is_start) = match &event {
            Event::Start(e) => (e.name.local, true),
            Event::End(name) => (name.local, false),
            Event::Text(text) => {
                if book && !description && body && !text.is_blank() {
                    found.text(&text.text)?;
                }
                continue;
            }
        };
        match name {
            "FictionBook" if !is_start => break,
            "FictionBook" => book = true,
            "description" => description = is_start,
            "title-info" => title = is_start,
            "document-info" => document = is_start,
            "publish-info" => publish = is_start,
            "body" => body = is_start,
            _ => {}
        }
        if !(book && description) {
            continue;
        }
        if title && is_start {
            let part = ["first-name", "middle-name", "last-name", "nickname"].iter().position(|n| *n == name);
            match name {
                "author" => author = true,
                _ if author => if let Some(part) = part { names[part] = reader.text(false)? },
                "book-title" => found.say(property::TITLE, reader.text(false)?)?,
                "annotation" => found.say(property::DESCRIPTION, reader.text(true)?.trim())?,
                "lang" => found.say(property::LANGUAGE, reader.text(false)?)?,
                "genre" => found.say(property::GENRE, reader.text(false)?)?,
                _ => {}
            }
        } else if title {
            author = false;
            let [first, middle, last, nickname] = std::mem::take(&mut names);
            let whole = [first, middle, last].into_iter().filter(|n| !n.is_empty()).collect::<Vec<_>>().join(" ");
            let name = if whole.is_empty() { nickname } else { whole };
            if !name.is_empty() {
                found.say(property::AUTHOR, name)?;
            }
        } else if document {
            match (name, &event) {
                ("date", Event::Start(element)) => {
                    let value = element.attributes.iter().find(|(n, _)| n.full == "value").map_or("", |(_, v)| v);
                    // One in words would come first.
                    if value.contains(' ') {
                        return Err(Stop::Theirs);
                    }
                    found.add(property::CREATED, dates::of_document(&reader.text(false)?)?)?;
                }
                ("program-used", Event::Start(_)) => found.say(property::PROGRAM, reader.text(false)?)?,
                ("publisher", Event::Start(_)) => found.say(property::COPYRIGHT, reader.text(false)?)?,
                ("date" | "program-used" | "publisher", _) => return Err(Stop::Theirs),
                _ => {}
            }
        } else if publish {
            match (name, is_start) {
                ("publisher", true) => found.say(property::PUBLISHER, reader.text(false)?)?,
                ("year", true) => if let Some(year) = whole(&reader.text(false)?) { found.count(property::YEAR, year)? },
                ("publisher" | "year", false) => return Err(Stop::Theirs),
                _ => {}
            }
        }
    }
    reader.finish()?;
    Ok(found)
}

pub fn packed_book(zip: &Zip) -> Read<Found> {
    let mut names = zip.names();
    match (names.next(), names.next()) {
        (Some(name), None) if name.ends_with(".fb2") && !name.contains('/') => book(&zip.read(name)?.ok_or(Stop::Theirs)?),
        _ => Err(Stop::Theirs),
    }
}

// ---- Krita

pub fn krita(zip: &Zip) -> Read<Found> {
    let mut found = Found::default();
    found.kind(kind::IMAGE);
    let main = zip.read("maindoc.xml")?.ok_or(Stop::Theirs)?;
    let mut reader = Reader::new(&main)?;
    while let Some(element) = reader.next_element()? {
        if element.name.local != "IMAGE" {
            continue;
        }
        for (name, property) in [("width", property::WIDTH), ("height", property::HEIGHT)] {
            let size = element.attributes.iter().find(|(n, _)| n.full == name).and_then(|(_, value)| whole(value));
            if let Some(size) = size.filter(|s| *s != 0) {
                found.count(property, size)?;
            }
        }
        break;
    }
    reader.finish()?;
    let info = zip.read("documentinfo.xml")?.ok_or(Stop::Theirs)?;
    let mut reader = Reader::new(&info)?;
    if reader.next_element()?.is_none_or(|e| e.name.local != "document-info") {
        return Err(Stop::Theirs);
    }
    while let Some(part) = reader.next_element()? {
        if !matches!(part.name.local, "about" | "author") {
            reader.text(true)?;
            continue;
        }
        while let Some(element) = reader.next_element()? {
            let property = match (part.name.local, element.name.local) {
                ("about", "title") => property::TITLE,
                ("about", "license") => property::LICENSE,
                ("about", "keyword") => property::KEYWORDS,
                ("about", "abstract") => property::DESCRIPTION,
                ("about", "creation-date") => property::CREATED,
                ("author", "full-name") => property::AUTHOR,
                _ => {
                    reader.text(true)?;
                    continue;
                }
            };
            let text = reader.text(false)?;
            match property {
                property::CREATED | property::AUTHOR if text.is_empty() => {}
                // Here only whole dates count.
                property::CREATED if text.len() < 10 || text.as_bytes()[4] != b'-' => return Err(Stop::Theirs),
                property::CREATED => found.add(property, dates::of_document(&text)?)?,
                _ => found.say(property, text)?,
            }
        }
    }
    reader.finish()?;
    Ok(found)
}

// ---- Drawings

pub fn drawing(xml: &[u8]) -> Read<Found> {
    let mut found = Found::default();
    found.kind(kind::IMAGE);
    let tree = Tree::read(xml)?;
    if !tree.is(SVG, "svg") {
        return Ok(found);
    }
    for element in tree.elements().filter(|e| e.name().space == SVG) {
        match element.name().local {
            "metadata" => {
                let rdf = element.first("RDF").filter(|r| r.name().space == RDF);
                let work = rdf.and_then(|r| r.first("Work")).filter(|w| w.name().space == CREATIVE);
                if let Some(work) = work {
                    about(&mut found, work)?;
                }
            }
            "defs" => {}
            _ => {
                let mut ahead = vec![element];
                while let Some(element) = ahead.pop() {
                    match element.name() {
                        name if name.space != SVG => {}
                        name if matches!(name.local, "g" | "a") => ahead.extend(element.elements().rev()),
                        name if name.local == "text" => found.text(&element.text())?,
                        _ => {}
                    }
                }
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::super::found::tests::show;
    use super::super::zip::tests::{file, zip};
    use super::*;

    const HEAD: &str = r#"xmlns:o="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:m="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" xmlns:dc="http://purl.org/dc/elements/1.1/""#;

    fn packed(members: &[(&str, &str)], read: impl Fn(&Zip) -> Read<Found>) -> Read<(String, String)> {
        let file = file(&zip(&members.iter().map(|(name, text)| (*name, text.as_bytes(), true, false)).collect::<Vec<_>>()));
        read(&Zip::open(&file)?).map(show)
    }

    #[test]
    fn open_documents() -> Read<()> {
        dates::prepare();
        let meta = format!(r#"<o:document-meta {HEAD}><o:meta><dc:title>A <x>title</x></dc:title><m:keyword>k</m:keyword><m:keyword>l</m:keyword><m:creation-date>2024-01-02T03:04:05.5Z</m:creation-date><m:document-statistic m:page-count="3" m:word-count="x" word-count="4"/><dc:description/></o:meta></o:document-meta>"#);
        let content = format!(r#"<o:document-content {HEAD}><o:styles>no</o:styles><o:body>one <b>two</b> <c>three&amp;four</c></o:body>five</o:document-content>"#);
        let kind = "application/vnd.oasis.opendocument.spreadsheet-template";
        let (words, about) = packed(&[("mimetype", kind), ("meta.xml", &meta), ("content.xml", &content)], |z| open_document(z, kind))?;
        assert_eq!(words, "T5, T6, X15-a, X15-title, X18-3, X24-2024-01-02T03:04:05Z, X25-k, X25-l, four 4, one 1, three 3, two 2");
        assert_eq!(about, r#"{"15":"A title","18":3,"24":"2024-01-02T03:04:05.500Z","25":["k","l"],"78":"","M":"a/b"}"#);
        assert_eq!(packed(&[("content.xml", &content)], |z| open_document(z, kind)), Err(Stop::Theirs));
        assert!(is_open(kind) && is_open("application/vnd.oasis.opendocument.text-master-template") && !is_open("application/vnd.oasis.opendocument.chart") && !is_open("text"));
        Ok(())
    }

    #[test]
    fn office_documents() -> Read<()> {
        dates::prepare();
        let relations = format!(r#"<Relationships xmlns="{PACKAGE}"><Relationship Type="{CORE_PART}" Target="/docProps/my.xml"/></Relationships>"#);
        let core = format!(r#"<c:coreProperties xmlns:c="{CORE}" xmlns:d="http://purl.org/dc/elements/1.1/" xmlns:t="http://purl.org/dc/terms/"><d:creator>Me</d:creator><t:created>2024-01-02</t:created><d:title/><c:keywords>a b<c:value>c</c:value> </c:keywords></c:coreProperties>"#);
        let app = "<Properties><Pages> 4 </Pages><Words>1.5</Words><Application>Mine</Application></Properties>";
        let rest = [("_rels/.rels", &*relations), ("docProps/my.xml", &core), ("docProps/app.xml", app)];
        let text = r#"<w:d xmlns:w="w"><w:p><w:t>one</w:t><w:x>no</w:x></w:p><w:tbl><w:t>two </w:t><w:t>three</w:t></w:tbl></w:d>"#;
        let (words, about) = packed(&[&rest[..], &[("word/document.xml", text)]].concat(), office_document)?;
        assert_eq!(about, r#"{"14":"Me","17":"Mine","18":4,"24":"2024-01-02T00:00:00.000","25":["a b","c"],"M":"a/b"}"#);
        assert!(words.starts_with("T5, X14-me, ") && words.ends_with(", one 1, three 3, two 2"), "{words}");
        let slide = |text: &str| format!(r#"<a:x xmlns:a="a"><a:t>{text}</a:t></a:x>"#);
        let (words, _) = packed(&[&rest[..], &[("ppt/slides/slide2.xml", &*slide("two")), ("ppt/slides/slide10.xml", &slide("ten")), ("ppt/slides/_rels/x", "")]].concat(), office_document)?;
        assert!(words.starts_with("T5, T7, ") && words.ends_with(", ten 1, two 2"), "{words}");
        let (words, _) = packed(&[&rest[..], &[("xl/sharedStrings.xml", "<sst><si><t>one</t></si></sst>")]].concat(), office_document)?;
        assert!(words.starts_with("T5, T6, ") && words.ends_with(", one 1"), "{words}");
        assert_eq!(packed(&[("word/document.xml", text)], office_document), Err(Stop::Theirs));
        Ok(())
    }

    #[test]
    fn books() -> Read<()> {
        dates::prepare();
        let text = "<FictionBook><description><title-info><genre>sf</genre><author><first-name>A</first-name><last-name>B</last-name><home-page>x</home-page></author><book-title>T</book-title><annotation> <p>one</p>\n<p>two</p> </annotation><author><nickname>N</nickname></author></title-info><document-info><date value='x'>2008</date><publisher>P</publisher></document-info><publish-info><year>1999</year></publish-info></description><body><p>some <b>text</b></p></body><binary>no</binary></FictionBook>";
        let (words, about) = show(book(text.as_bytes())?);
        assert_eq!(about, r#"{"14":["A B","N"],"15":"T","22":"P","24":"2008-01-01T00:00:00.000Z","4":"sf","7":1999,"78":"one\ntwo","M":"a/b"}"#);
        assert!(words.ends_with(", some 1, text 2"), "{words}");
        assert!(packed(&[("a.fb2", text)], packed_book).is_ok() && packed(&[("a.fb2", text), ("b", "")], packed_book).is_err());
        Ok(())
    }

    #[test]
    fn pictures() -> Read<()> {
        dates::prepare();
        let main = "<!DOCTYPE DOC PUBLIC '-//KDE//DTD krita 2.0//EN' 'http://www.calligra.org/DTD/krita-2.0.dtd'><DOC><IMAGE width='30' height='0'><x/></IMAGE></DOC>";
        let info = "<document-info><about><title>T</title><x><y/></x><creation-date>2024-01-02T03:04:05</creation-date><abstract> </abstract></about><z>z</z><author><full-name>Me</full-name><title>no</title></author></document-info>";
        let about = packed(&[("maindoc.xml", main), ("documentinfo.xml", info)], krita)?.1;
        assert_eq!(about, r#"{"14":"Me","15":"T","24":"2024-01-02T03:04:05.000","26":30,"78":" ","M":"a/b"}"#);
        let svg = format!("<svg xmlns='{SVG}' xmlns:r='{RDF}' xmlns:c='{CREATIVE}' xmlns:d='{}'><metadata><r:RDF><c:Work><d:title>T</d:title><d:date>1</d:date></c:Work></r:RDF></metadata><defs><text>no</text></defs><g><text>one<tspan>two</tspan></text><a><text>three</text></a><rect/></g><text>four</text></svg>", DUBLIN[0]);
        let (words, about) = show(drawing(svg.as_bytes())?);
        assert_eq!((&*words, &*about), ("T4, X15-t, four 3, onetwo 1, three 2", r#"{"15":"T","M":"a/b"}"#));
        Ok(())
    }
}
