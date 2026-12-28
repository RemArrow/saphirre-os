// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What is in documents. Made-up ones of every kind that ours can read, in many languages and with everything that such a
//! file may have, go to both. All words, their places and all properties have to be the same.
//!
//! Different on purpose:
//! - KDE's guesses in which encoding a text is, also when it's good UTF-8, and is wrong with some. Ours reads those as UTF-8.
//! - Of a table in which a quote is never closed, KDE's never comes to the end. Ours reads it.
//! - What isn't a text, but has more than 32 MB of it, or 8 million words, ours doesn't read.
use super::extractor::{Case, Done};
use super::*;
use anyhow::anyhow;
use std::fmt::Write as _;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::sync::LazyLock;

#[path = "../../src/extractor/found.rs"]
#[allow(dead_code, reason = "only for the next two")]
mod found;
#[path = "../../src/extractor/talk.rs"]
#[allow(dead_code, reason = "the other half is ours")]
mod talk;
#[path = "../../src/extractor/zip.rs"]
#[allow(dead_code, reason = "only to make some")]
mod zip;

/// Everything belongs into the index, and nothing is too odd to look into.
pub const EVERYTHING: &str = "[General]\nexclude mimetypes=\nexclude filters=\nexclude filters version=9\nindex hidden folders=true\n";

const WORDS: &[&str] = &[
    "house", "Tree", "window", "the", "a", "I", "Größe", "straße", "Übung", "naïve", "café", "Ελλάδα", "κόσμος", "Москва", "слово", "Україна", "שלום", "עולם", "سلام", "العالم", "नमस्ते", "दुनिया", "สวัสดีครับ", "ภาษาไทย",
    "日本語", "テスト", "中文文字", "한국어", "문서", "e\u{301}te\u{301}", "ﬁsh", "x_y", "don't", "e-mail", "3.14", "1,000", "2024-05-06", "a@b.org", "C++", "50%", "§5", "…", "–", "🐈", "👩‍🚀", "ǅ", "İstanbul", "ı", "ﷺ", "\u{200b}", "soft\u{ad}hyphen",
    "Ω", "½", "x²", "ⅷ", "𝔘nicode", "𠀋", "\u{a0}", "\u{2003}", "%", "\"quoted\"", "say\"so\"now", "'single'", "(brackets)", "[more]", "{and}", "<tag>", "&", "a&b;", "]]", "--", "\\n", "/usr/bin", "https://example.org/?q=1&r=2",
];

/// Some words, with whatever stands between words
fn text(random: &mut Random, most: u64) -> String {
    let count = random.below(most + 1);
    (0..count).map(|_| random.one(WORDS).to_owned() + random.one(&[" ", " ", " ", " ", "  ", "\t", ", ", ". ", "", "\n", "-", "/"])).collect()
}

/// Several of the same thing
fn some(random: &mut Random, most: u64, make: impl Fn(&mut Random) -> String) -> String { (0..random.below(most + 1)).map(|_| make(random)).collect() }

// ---- XML

/// Text inside of an element
fn escaped(random: &mut Random, text: &str) -> String {
    text.chars().map(|c| match c {
        '<' => random.one(&["&lt;", "&#60;", "&#x3c;"]).into(),
        '&' => random.one(&["&amp;", "&#38;"]).into(),
        '>' => random.one(&["&gt;", "&#62;"]).into(),
        '"' if random.below(2) == 0 => "&quot;".into(),
        '\'' if random.below(2) == 0 => "&apos;".into(),
        c if random.below(40) == 0 => format!("&#{};", c as u32),
        c if random.below(40) == 0 => format!("&#x{:X};", c as u32),
        c => c.into(),
    }).collect()
}

/// Whatever may stand between two elements
fn between(random: &mut Random) -> String {
    match random.below(14) {
        0 => "\n".into(),
        1 => "\r\n  ".into(),
        2 => "<!-- a <b>comment</b> & more -->".into(),
        3 => "<?some thing?>".into(),
        4 => " \t ".into(),
        _ => String::new(),
    }
}

/// Text with everything that can be in it
fn marked(random: &mut Random, most: u64) -> String {
    let mut all = String::new();
    for _ in 0..=random.below(3) {
        let text = text(random, most);
        all += &match random.below(8) {
            0 => format!("<![CDATA[{}]]>", text.replace("]]", "")),
            1 => between(random),
            2 => " ".into(),
            _ => escaped(random, &text),
        };
    }
    all
}

/// An element with this text in it, and sometimes with others around some of it
fn element(random: &mut Random, name: &str, most: u64) -> String {
    match random.below(12) {
        0 => format!("<{name}/>"),
        1 => format!("<{name} ></{name}\n>"),
        2 => format!("<{name}>{}<x y='1'>{}</x>{}</{name}>", marked(random, 2), marked(random, 2), marked(random, 2)),
        _ => format!("<{name}>{}</{name}>", marked(random, most)),
    }
}

fn start(random: &mut Random) -> String { random.one(&["<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n", "<?xml version='1.0' encoding='utf-8' standalone='yes'?>", "<?xml version=\"1.0\"?>\r\n", "", "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>"]).into() }

const DATES: &[&str] = &[
    "2024-05-06T07:08:09Z", "2024-05-06T07:08:09", "2023-12-31T23:59:59.123456789", "2019-03-31T01:30:00.5", "2012-02-29", "1999-01-02T03:04:05+02:00", "2001-02-03T04:05:06-0730", "2024-05-06T07:08:09.999Z", "2024", "2024-07", "24.12.2020",
    "2024-10-27T02:30:00", "1965-01-02T03:04:05", "1890-01-02T03:04:05Z", "2050-06-07T08:09:10.25", "2024-05-06T07:08:09+00:00", "1980-04-06T02:30:00",
    // Odd ones
    "", "yesterday", "2024-13-01", "2024-05-06 07:08:09", "2024-05-06T07:08", "2024-03-31T02:30:00", "2024-05-06T24:00:00", "2024-05-06T07:08:09.9999", " 2024-05-06 ", "0000-01-01",
];

fn date(random: &mut Random) -> &'static str { DATES[if random.below(6) == 0 { random.below(DATES.len() as u64) } else { random.below(17) } as usize] }

const DUBLIN: &[&str] = &["title", "creator", "subject", "description", "language", "publisher", "date"];

/// Elements in any order
fn shuffled(random: &mut Random, mut all: Vec<String>) -> String {
    let mut text = String::new();
    while !all.is_empty() {
        let at = random.below(all.len() as u64) as usize;
        text += &(all.swap_remove(at) + &between(random));
    }
    text
}

/// Most of these
fn picked(random: &mut Random, names: &[&str], make: impl Fn(&mut Random, &str) -> String) -> Vec<String> {
    let mut all = Vec::new();
    for name in names {
        if random.below(3) != 0 {
            all.push(make(random, name));
        }
    }
    all
}

fn dublin(random: &mut Random, prefix: &str) -> Vec<String> { picked(random, DUBLIN, |random, n| element(random, &format!("{prefix}:{n}"), 4)) }

type Member = (&'static str, String);

fn zipped(random: &mut Random, members: &[Member]) -> Vec<u8> {
    let all: Vec<_> = members.iter().map(|(name, text)| (*name, text.as_bytes(), *name != "mimetype" && random.below(5) != 0, random.below(3) == 0)).collect();
    zip::tests::zip(&all)
}

// ---- LibreOffice

const OPEN: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" office:version="1.3""#;

fn open_about(random: &mut Random) -> String {
    let mut all = dublin(random, "dc");
    all.extend((0..random.below(4)).map(|_| element(random, "meta:keyword", 2)));
    all.push(element(random, "meta:generator", 2));
    all.push(format!("<meta:creation-date>{}</meta:creation-date>", date(random)));
    let number = random.one(&["3", "0", "-1", " 12 ", "many", "", "99999999999", "1.5"]);
    all.push(random.one(&[format!("<meta:document-statistic meta:page-count=\"{number}\" meta:word-count=\"120\"/>"), format!("<meta:document-statistic page-count='{number}'/>"), String::new()]));
    let all = shuffled(random, all);
    match random.below(20) { 0 => String::new(), 1 => "<office:meta/>".into(), _ => format!("{}<office:meta>{all}</office:meta>{}", between(random), between(random)) }
}

fn open_body(random: &mut Random) -> String {
    let body = some(random, 12, |random| match random.below(5) {
        0 => element(random, "text:h", 6),
        1 => format!("<text:p>{}<text:span text:style-name='a &amp; b'>{}</text:span><text:s/>{}</text:p>", marked(random, 5), marked(random, 5), marked(random, 5)),
        2 => format!("<table>{}</table>", some(random, 5, |random| format!("<cell>{}</cell>{}", marked(random, 3), between(random)))),
        3 => between(random),
        _ => element(random, "text:p", 20),
    });
    format!("<office:font-face-decls>{}</office:font-face-decls>{}<office:body><office:text>{body}</office:text>{}</office:body>{}", marked(random, 2), between(random), between(random), between(random))
}

const OPEN_KINDS: &[(&str, &str)] = &[
    ("odt", "text"), ("ott", "text-template"), ("odm", "text-master"), ("odp", "presentation"), ("otp", "presentation-template"), ("ods", "spreadsheet"), ("ots", "spreadsheet-template"), ("odg", "graphics"), ("otg", "graphics-template"),
];

fn open_document(random: &mut Random) -> (String, Vec<u8>) {
    let (ending, kind) = random.one(OPEN_KINDS);
    let root = |random: &mut Random, name: &str, inside: String| format!("{}<office:{name} {OPEN}>{inside}</office:{name}>{}", start(random), between(random));
    let about = open_about(random);
    let body = open_body(random);
    let members = [
        ("mimetype", format!("application/vnd.oasis.opendocument.{kind}")), ("content.xml", root(random, "document-content", body)), ("styles.xml", "<a/>".into()), ("meta.xml", root(random, "document-meta", about)),
        ("Pictures/", String::new()), ("META-INF/manifest.xml", "<manifest/>".into()),
    ];
    (ending.into(), zipped(random, &members))
}

fn flat_document(random: &mut Random) -> (String, Vec<u8>) {
    let (ending, kind) = random.one(&[("fodt", "text"), ("fodp", "presentation"), ("fods", "spreadsheet"), ("fodg", "graphics")]);
    let start = random.one(&["<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n", "<?xml version='1.0'?>"]);
    (ending.into(), format!("{start}<office:document {OPEN} office:mimetype=\"application/vnd.oasis.opendocument.{kind}\">{}{}</office:document>\n", open_about(random), open_body(random)).into())
}

// ---- Office

const RELATED: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn relations(random: &mut Random, main: &str) -> (String, &'static str, &'static str) {
    let (core, app) = (random.one(&["docProps/core.xml", "docProps/core.xml", "my/core props.xml"]), random.one(&["docProps/app.xml", "docProps/app.xml", "docProps/my-app.xml"]));
    let slash = random.one(&["", "/"]);
    let mut all = vec![
        format!("<Relationship Id=\"rId1\" Type=\"{RELATED}/officeDocument\" Target=\"{main}\"/>"),
        format!("<Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"{slash}{core}\"/>"),
    ];
    if random.below(5) != 0 {
        all.push(format!("<Relationship Id=\"rId3\" Type=\"{}\" Target=\"{app}\"/>", random.one(&[format!("{RELATED}/extended-properties"), "http://purl.oclc.org/ooxml/officeDocument/relationships/extendedProperties".into()])));
    }
    let all = shuffled(random, all);
    (format!("{}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{all}</Relationships>", start(random)), core, app)
}

fn office_about(random: &mut Random) -> [String; 2] {
    let mut all = dublin(random, "dc");
    all.push(format!("<dcterms:created xsi:type=\"dcterms:W3CDTF\">{}</dcterms:created>", date(random)));
    all.push(format!("<dcterms:modified>{}</dcterms:modified>", date(random)));
    all.push(match random.below(4) {
        0 => format!("<cp:keywords>{}</cp:keywords>", some(random, 3, |random| format!("<cp:value>{}</cp:value>{}", marked(random, 2), between(random)))),
        1 => String::new(),
        _ => element(random, "cp:keywords", 5),
    });
    all.push(element(random, "cp:lastModifiedBy", 2));
    let core = format!("{}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{}</cp:coreProperties>", start(random), shuffled(random, all));
    let count = |random: &mut Random| random.one(&["3", "0", "17", " 4", "x", ""]);
    let mut all = picked(random, &["Pages", "Slides", "Words", "Lines", "Characters"], |random, n| format!("<{n}>{}</{n}>", count(random)));
    all.push(element(random, "Application", 2));
    [core, format!("{}<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\" xmlns:vt=\"v\">{}</Properties>", start(random), shuffled(random, all))]
}

fn office_document(random: &mut Random) -> (String, Vec<u8>) {
    let (ending, main, group) = random.one(&[
        ("docx", "word/document.xml", "wordprocessingml.document"), ("docx", "word/document.xml", "wordprocessingml.document"), ("dotx", "word/document.xml", "wordprocessingml.template"), ("xlsx", "xl/workbook.xml", "spreadsheetml.sheet"),
        ("xltx", "xl/workbook.xml", "spreadsheetml.template"), ("pptx", "ppt/presentation.xml", "presentationml.presentation"), ("ppsx", "ppt/presentation.xml", "presentationml.slideshow"), ("potx", "ppt/presentation.xml", "presentationml.template"),
        ("3mf", "3D/model.xml", "x"), ("oxps", "FixedDocSeq.fdseq", "x"),
    ]);
    let types = format!("{}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Override PartName=\"/{main}\" ContentType=\"application/vnd.openxmlformats-officedocument.{group}.main+xml\"/></Types>", start(random));
    let (relations, core_name, app_name) = relations(random, main);
    let [core, app] = office_about(random);
    let mut members = vec![("[Content_Types].xml", types), ("_rels/.rels", relations)];
    match &main[..2] {
        "wo" => {
            let text = some(random, 12, |random| match random.below(6) {
                0 => format!("<w:tbl><w:tr>{}</w:tr></w:tbl>", some(random, 4, |random| format!("<w:tc><w:p><w:r><w:t>{}</w:t></w:r></w:p></w:tc>", marked(random, 3)))),
                1 => format!("<w:p><w:pPr><w:tabs/><w:u/></w:pPr>{}</w:p>", marked(random, 2)),
                _ => format!("<w:p><w:r><w:rPr><w:b/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r>{}<w:r><w:tab/><w:t>{}</w:t></w:r></w:p>", marked(random, 6), between(random), marked(random, 6)),
            });
            members.push(("word/document.xml", format!("{}<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{text}</w:body></w:document>", start(random))));
            members.push(("word/styles.xml", "<w/>".into()));
        }
        "xl" => {
            let text = some(random, 12, |random| match random.below(4) {
                0 => format!("<si><r><rPr><b/></rPr><t>{}</t></r><r><t xml:space='preserve'>{}</t></r></si>", marked(random, 3), marked(random, 3)),
                _ => format!("<si>{}</si>", element(random, "t", 4)),
            });
            members.push(("xl/workbook.xml", "<workbook/>".into()));
            if random.below(6) != 0 {
                members.push(("xl/sharedStrings.xml", format!("{}<sst xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" count=\"3\">{text}</sst>", start(random))));
            }
        }
        "pp" => {
            members.push(("ppt/presentation.xml", "<presentation/>".into()));
            for name in ["ppt/slides/slide1.xml", "ppt/slides/slide10.xml", "ppt/slides/slide2.xml", "ppt/slides/slide3.xml"].iter().take(random.below(5) as usize) {
                let text = some(random, 6, |random| format!("<a:p><a:tcPr/><a:r>{}</a:r>{}</a:p>", element(random, "a:t", 5), between(random)));
                members.push((name, format!("{}<p:sld xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:p=\"p\"><p:cSld>{text}</p:cSld></p:sld>", start(random))));
            }
            members.push(("ppt/slides/_rels/slide1.xml.rels", "<Relationships/>".into()));
        }
        _ => members.push((main, "<model/>".into())),
    }
    if random.below(10) != 0 {
        members.push((core_name, core));
    }
    if random.below(10) != 0 {
        members.push((app_name, app));
    }
    (ending.into(), zipped(random, &members))
}

// ---- Books, pictures, drawings, and any other XML

fn book(random: &mut Random) -> (String, Vec<u8>) {
    let author = |random: &mut Random| {
        let names = picked(random, &["first-name", "middle-name", "last-name", "nickname", "email", "id"], |random, n| format!("<{n}>{}</{n}>{}", marked(random, 1), between(random))).concat();
        format!("<author>{names}</author>")
    };
    let mut title = vec![author(random), format!("<book-title>{}</book-title>", marked(random, 5)), format!("<annotation><p>{}</p>{}<p>{}</p></annotation>", marked(random, 9), between(random), marked(random, 9)), format!("<lang>{}</lang>", random.one(&["en", "ru", ""]))];
    title.extend((0..random.below(3)).map(|_| author(random)));
    title.extend((0..random.below(3)).map(|_| format!("<genre>{}</genre>", marked(random, 1))));
    title.push(random.one(&["<coverpage><image l:href='#a'/></coverpage>", "<translator><first-name>T</first-name></translator>", "<sequence name='x' number='1'/>", ""]).into());
    let title = shuffled(random, title);
    let mut document = vec![author(random), format!("<program-used>{}</program-used>", marked(random, 2)), "<version>1.0</version>".into()];
    document.push(format!("<date{}>{}</date>", random.one(&["", " value=\"2009-10-11\"", " value=\"\"", " value='Sun May 6 07:08:09 2001'"]), date(random)));
    if random.below(2) == 0 {
        document.push(format!("<publisher>{}</publisher>", marked(random, 2)));
    }
    let document = shuffled(random, document);
    let publish = vec![format!("<publisher>{}</publisher>", marked(random, 2)), format!("<year>{}</year>", random.one(&["1999", " 2001 ", "soon", "", "-5"])), "<isbn>123-4</isbn>".into()];
    let publish = shuffled(random, publish);
    let section = |random: &mut Random| format!("<section><title><p>{}</p></title>{}</section>{}", marked(random, 5), some(random, 6, |random| element(random, "p", 12)), between(random));
    let text = format!(
        "{}<FictionBook xmlns=\"http://www.gribuser.ru/xml/fictionbook/2.0\" xmlns:l=\"http://www.w3.org/1999/xlink\">{}<description><title-info>{title}</title-info>{}<document-info>{document}</document-info><publish-info>{publish}</publish-info></description><body>{}</body>{}<binary id=\"a\">AAAA</binary></FictionBook>",
        random.one(&["<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n", "<?xml version='1.0' encoding='utf-8'?>"]), between(random), between(random), some(random, 4, section), random.one(&["", "<body name='notes'><p>a note</p></body>"])
    );
    if random.below(3) == 0 { ("fb2.zip".into(), zipped(random, &[("book.fb2", text)])) } else { ("fb2".into(), text.into()) }
}

fn krita(random: &mut Random) -> (String, Vec<u8>) {
    let size = |random: &mut Random| random.one(&["1920", "0", "17", "x", " 5 ", ""]);
    let main = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE DOC PUBLIC '-//KDE//DTD krita 2.0//EN' 'http://www.calligra.org/DTD/krita-2.0.dtd'>\n<DOC xmlns=\"http://www.calligra.org/DTD/krita\" editor=\"Krita\">\n <IMAGE width=\"{}\" height=\"{}\" name=\"x\">\n  <layers><layer name=\"a\"/></layers>\n </IMAGE>\n</DOC>\n", size(random), size(random));
    let field = |random: &mut Random, name: &str| format!("<{name}>{}</{name}>", marked(random, 4));
    let mut about = picked(random, &["title", "description", "subject", "abstract", "keyword", "license", "initial-creator", "editing-cycles"], field);
    about.push(format!("<creation-date>{}</creation-date>", date(random)));
    let about = shuffled(random, about);
    let author = picked(random, &["full-name", "creator-first-name", "position", "title"], field);
    let author = shuffled(random, author);
    let info = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE document-info PUBLIC '-//KDE//DTD document-info 1.1//EN' 'http://www.calligra.org/DTD/document-info-1.1.dtd'>\n<document-info xmlns=\"http://www.calligra.org/DTD/document-info\">\n <about>{about}</about>\n <author>{author}</author>\n</document-info>\n");
    ("kra".into(), zipped(random, &[("mimetype", "application/x-krita".into()), ("maindoc.xml", main), ("documentinfo.xml", info), ("preview.png", "x".into())]))
}

fn drawing(random: &mut Random) -> (String, Vec<u8>) {
    let shape = |random: &mut Random| match random.below(7) {
        0 => format!("<g fill='red'>{}<text x='1'>{}<tspan>{}</tspan></text>{}</g>", between(random), marked(random, 3), marked(random, 3), element(random, "text", 3)),
        1 => format!("<a xlink:href='x'>{}<g>{}</g></a>", element(random, "text", 3), element(random, "svg:text", 3)),
        2 => format!("<defs>{}</defs>", element(random, "text", 3)),
        3 => "<rect width='5' height=\"6\"/>".into(),
        4 => format!("<title>{}</title><style>a {{ b: c }}</style>", marked(random, 3)),
        5 => between(random),
        _ => element(random, "text", 5),
    };
    let mut about = dublin(random, "dc");
    about.push(format!("<dcterms:created>{}</dcterms:created>", date(random)));
    about.push("<cc:license rdf:resource='x'/>".into());
    about.push(format!("<dc:creator><cc:Agent>{}</cc:Agent></dc:creator>", element(random, "dc:title", 3)));
    let about = shuffled(random, about);
    let metadata = match random.below(6) { 0 => String::new(), 1 => format!("<metadata><x/>{about}</metadata>"), _ => format!("<metadata id='m'>{}<rdf:RDF><cc:Work rdf:about=''>{about}</cc:Work></rdf:RDF></metadata>", between(random)) };
    let text = format!(
        "{}{}<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:svg=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:cc=\"http://creativecommons.org/ns#\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" width=\"10\">{}{metadata}{}</svg>\n",
        random.one(&["<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n", "<?xml version='1.0'?>"]), random.one(&["", "<!-- Made by hand -->\n", "<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\n"]), some(random, 2, shape), some(random, 8, shape)
    );
    if random.below(4) == 0 {
        let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        packed.write_all(text.as_bytes()).expect("memory");
        return ("svgz".into(), packed.finish().expect("memory"));
    }
    ("svg".into(), text.into())
}

fn any_xml(random: &mut Random) -> (String, Vec<u8>) {
    fn part(random: &mut Random, depth: u64) -> String {
        let name = random.one(&["item", "b", "x:c", "long-name_1.2", "channel"]);
        let inside = some(random, 4, |random| if depth < 6 && random.below(2) == 0 { part(random, depth + 1) } else { marked(random, 4) });
        let about = random.one(&["", " a=\"1 &lt; 2\"", " x:a='\"' a='b'", " xml:lang=\"de\"", " xmlns:x='other'"]);
        format!("<{name}{about}>{inside}</{name}>")
    }
    let (ending, root, more) = random.one(&[("xml", "root", ""), ("rss", "rss", " version='2.0'"), ("qrc", "RCC", ""), ("ui", "ui", " version='4.0'"), ("kml", "kml", ""), ("xsl", "stylesheet", ""), ("glade", "interface", ""), ("xhtml", "html", " xmlns='http://www.w3.org/1999/xhtml'"), ("gpx", "gpx", ""), ("ts", "TS", " version='2.1'"), ("docbook", "article", "")]);
    let kind = if random.below(4) == 0 { format!("<!DOCTYPE {root}>") } else { String::new() };
    (ending.into(), format!("{}{kind}{}<{root}{more} xmlns:x='u'>{}</{root}>{}", start(random), between(random), some(random, 5, |random| part(random, 0)), between(random)).into())
}

// ---- Plain ones

/// The same text as somebody else would have saved it. Most of these are for KDE's program to guess.
fn encoded(random: &mut Random, text: &str) -> Vec<u8> {
    let wide = |mark: &str, order: fn(u16) -> [u8; 2]| (mark.to_owned() + text).encode_utf16().flat_map(order).collect();
    match random.below(12) {
        0 => wide("\u{feff}", u16::to_le_bytes),
        1 => wide("\u{feff}", u16::to_be_bytes),
        2 => ["\u{feff}", text].concat().into(),
        3 if random.below(3) == 0 => wide("", u16::to_le_bytes),
        4 if random.below(2) == 0 => {
            let code = random.one(&["ISO-8859-1", "ISO-8859-2", "WINDOWS-1251", "KOI8-R", "SHIFT-JIS", "EUC-JP", "GB18030", "BIG5", "EUC-KR", "WINDOWS-1255", "ISO-8859-7", "UTF-32", "ISO-2022-JP", "UTF-7"]);
            // Letters that it doesn't have are left out.
            let mut child = Command::new("iconv").args(["-c", "-f", "UTF-8", "-t", code]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().expect("iconv");
            child.stdin.take().expect("input").write_all(text.as_bytes()).expect("iconv");
            child.wait_with_output().expect("iconv").stdout
        }
        _ => text.into(),
    }
}

fn plain(random: &mut Random) -> (String, Vec<u8>) {
    let ending = random.one(&["txt", "txt", "txt", "md", "c", "rs", "py", "json", "html", "desktop", "css", "js", "sh", "log", "tex", "ini", "yaml", "h", "cpp", "java", "tsv", "", "diff", "srt", "eml", "ics", "vcf"]);
    let end = random.one(&["\n", "\n", "\n", "\r\n", "\r", "\n\r"]);
    let size = random.one(&[3, 10, 10, 60]);
    let mut text: String = (0..random.below(size)).map(|_| text(random, 14).replace('\n', " ") + if random.below(12) == 0 { "\n" } else { end }).collect();
    if random.below(3) == 0 {
        text.truncate(text.trim_end().len());
    }
    if random.below(30) == 0 {
        text = "$€+ ".repeat(random.below(300) as usize) + &text;
    }
    if random.below(20) == 0 {
        text.insert_str(0, "\u{c}\t");
    }
    (ending.into(), encoded(random, &text))
}

fn table(random: &mut Random) -> (String, Vec<u8>) {
    let between = random.one(&[",", ";", "\t", ","]);
    let end = random.one(&["\n", "\r\n", "\n", "\r"]);
    let field = |random: &mut Random| {
        let text = text(random, 3);
        if text.contains(['"', '\n', ',', ';', '\t']) || random.below(4) == 0 {
            format!("{}\"{}\"{}", random.one(&["", "", "", " "]), text.replace('"', "\"\""), random.one(&["", "", "", "", " ", "x", "\"\""]))
        } else {
            text
        }
    };
    let columns = random.below(5) + 1;
    let mut text = String::new();
    for _ in 0..random.below(25) {
        let count = if random.below(9) == 0 { random.below(9) } else { columns };
        let row: Vec<String> = (0..count).map(|_| field(random)).collect();
        text += &(row.join(between) + end);
    }
    if random.below(3) == 0 {
        text.truncate(text.trim_end().len());
    }
    ("csv".into(), encoded(random, &text))
}

/// Whether every quote in this table is closed. If not, KDE's may never end.
fn is_closed(bytes: &[u8]) -> bool { bytes.iter().filter(|b| **b == b'"').count().is_multiple_of(2) }

fn translation(random: &mut Random) -> (String, Vec<u8>) {
    let quoted = |random: &mut Random| format!("\"{}\"", text(random, 5).replace('\\', "").replace('"', "\\\"").replace('\n', "\\n"));
    let mut text = format!("# {}\nmsgid \"\"\nmsgstr \"\"\n", text(random, 4).replace('\n', " "));
    for (name, value) in [("Project-Id-Version", "x"), ("POT-Creation-Date", "2024-01-02 03:04+0100"), ("PO-Revision-Date", "2024-02-03 04:05+0000"), ("Last-Translator", "Zoë Ünal <zoe@example.org>"), ("Language-Team", "Русский")] {
        if random.below(5) != 0 {
            _ = writeln!(text, "\"{name}: {value}{}\"", random.one(&["\\n", "\\n", "\\n", ""]));
        }
    }
    text += "\n";
    for _ in 0..random.below(25) {
        text += random.one(&["", "", "#: a.c:12\n", "#, fuzzy\n", "#, fuzzy, c-format\n", "#, c-format\n", "#. for you\n", "#~ msgid \"old\"\n#~ msgstr \"alt\"\n", "#| msgid \"x\"\n"]);
        if random.below(5) == 0 {
            text += &format!("msgctxt {}\n", quoted(random));
        }
        text += &format!("msgid {}\n", quoted(random));
        if random.below(4) == 0 {
            text += &format!("msgid_plural {}\nmsgstr[0] {}\nmsgstr[1] {}\n", quoted(random), random.one(&["\"\"", "\"x\""]), quoted(random));
        } else {
            text += &match random.below(4) { 0 => "msgstr \"\"\n".into(), 1 => format!("msgstr \"\"\n{}\n{}\n", quoted(random), quoted(random)), _ => format!("msgstr {}\n", quoted(random)) };
        }
        text += random.one(&["\n", "\n", "\n", "\n", "", "\n\n", "nonsense\n"]);
    }
    if random.below(4) == 0 {
        text.truncate(text.trim_end().len());
    }
    if random.below(12) == 0 {
        text = text.replace('\n', "\r\n");
    }
    ("po".into(), text.into())
}

fn postscript(random: &mut Random) -> (String, Vec<u8>) {
    let ending = random.one(&["ps", "eps"]);
    let end = random.one(&["\n", "\n", "\r\n"]);
    let mut lines = vec![if ending == "ps" { "%!PS-Adobe-3.0".to_owned() } else { "%!PS-Adobe-3.0 EPSF-3.0".into() }];
    for _ in 0..random.below(8) {
        let title = text(random, 4).replace('\n', " ");
        lines.push(match random.below(9) {
            0 => format!("%%Title: {title}"),
            1 => format!("%%Title: ({title})"),
            2 => format!("%%Pages: {}", random.one(&["3", " 12 ", "(atend)", "0", "3 1", ""])),
            3 | 4 => format!("%%CreationDate: {}", random.one(&["Mon May 6 07:08:09 2024", "(Mon May  6 07:08:09 2024)", "D:20240506070809+02'00'", "(D:20240506070809Z)", "D:20240506070809-01'30'", "2024-05-06", "Wed Dec 24 18:00:00 2008", "(D:20240506070809)", "6/5/24 7:08 AM"])),
            5 => "%%BoundingBox: 0 0 100 100".into(),
            6 => "% a comment".into(),
            7 => "%%EndComments".into(),
            _ => "/x 5 def".into(),
        });
    }
    lines.push("%%EndComments\n%%Title: too late\nshowpage".into());
    (ending.into(), lines.join(end).into())
}

/// Pictures without a picture, because nobody looks at that
fn picture(random: &mut Random) -> (String, Vec<u8>) {
    let mut all = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut add = |name: &[u8], bytes: &[u8]| {
        let mut sum = flate2::Crc::new();
        sum.update(name);
        sum.update(bytes);
        all.extend([&(bytes.len() as u32).to_be_bytes()[..], name, bytes, &sum.sum().to_be_bytes()].concat());
    };
    let size = |random: &mut Random| [0, random.below(5) as u8, random.below(256) as u8];
    let color = random.one(&[[8, 0], [8, 2], [8, 6], [16, 6], [4, 0]]);
    add(b"IHDR", &[&[0][..], &size(random), &[0], &size(random), &color, &[0, 0, random.below(2) as u8]].concat());
    for _ in 0..random.below(5) {
        let is_odd = random.below(6) == 0;
        let name = random.one(if is_odd { &["title", "Description", "Creation Time", "Source"][..] } else { &["Title", "Author", "Copyright", "Software", "Comment"] });
        let text = random.one(if is_odd { &["Sun, 06 Nov 1994 08:49:37 +0100", "a: b", "two  spaces", "Gr\u{f6}\u{df}e", "", "x\n\ny: z", " a "][..] } else { &["a note", "gnome-screenshot", "Created with GIMP", "(c) 2024, somebody", "1.0"] });
        match random.below(9) {
            0 => add(b"gAMA", &[0, 0, 0xb1, 0x8f]),
            1 => add(b"pHYs", &[0, 0, 0xb, 0x13, 0, 0, 0xb, 0x13, 1]),
            2 => add(b"iTXt", &[name.as_bytes(), b"\0\0\0de\0\0", text.as_bytes()].concat()),
            _ => add(b"tEXt", &[name.as_bytes(), b"\0", &text.chars().map(|c| c as u8).collect::<Vec<_>>()].concat()),
        }
    }
    (0..=random.below(3)).for_each(|_| add(b"IDAT", b"x\x9c\x03\0\0\0\0\x01"));
    if random.below(5) == 0 {
        add(b"tEXt", b"Title\0too late");
    }
    add(b"IEND", b"");
    ("png".into(), all)
}

type Make = fn(&mut Random) -> (String, Vec<u8>);
pub const KINDS: &[(&str, Make)] = &[
    ("text", plain), ("table", table), ("translation", translation), ("postscript", postscript), ("xml", any_xml), ("drawing", drawing), ("open", open_document), ("flat", flat_document), ("office", office_document), ("book", book), ("krita", krita), ("picture", picture),
];

// ---- What came of it

/// Our reader, without the rest of us
struct Reader {
    child: std::process::Child,
    line: UnixStream,
}

impl Reader {
    fn start(world: &World) -> Result<Self> {
        let (line, there) = UnixStream::pair()?;
        let mut command = world.command(PROGRAMS[1]);
        let child = command.env_remove("LD_PRELOAD").args(["extractor", "inside"]).stdin(std::os::fd::OwnedFd::from(there)).spawn()?;
        drop(command);
        let reader = Self { child, line };
        reader.hear()?;
        Ok(reader)
    }

    fn hear(&self) -> Result<u8> {
        let patience = talk::Patience::new(self.child.id(), Duration::from_mins(1), Duration::from_mins(5));
        Ok(talk::receive(&self.line, Some(&patience))?.context("it's gone")?.0)
    }

    /// What it says about a file
    fn ask(&self, path: &Path) -> Result<u8> {
        let file = fs::File::open(path)?;
        talk::send(&self.line, b'L', path.file_name().context("name")?.as_encoded_bytes(), Some(file.as_fd()))?;
        self.hear()?;
        talk::send(&self.line, b'R', b"", None)?;
        self.hear()
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        _ = self.child.kill();
        _ = self.child.wait();
    }
}
/// Makes a program that asks KDE's prober the way that its reader of texts does.
fn prober() -> Result<PathBuf> {
    const SOURCE: &str = r"
#include <KEncodingProber>
#include <QFile>
#include <QStringDecoder>
#include <cstdio>
int main(int count, char **files) {
    for (int i = 1; i < count; i++) {
        QFile file(QString::fromUtf8(files[i]));
        if (!file.open(QIODevice::ReadOnly)) return 1;
        const QByteArray start = file.read(256 * 1024);
        const char *name = nullptr;
        KEncodingProber prober(KEncodingProber::Universal);
        if (auto known = QStringConverter::encodingForData(QByteArrayView(start).first(qMin<qsizetype>(16, start.size())))) {
            name = QStringConverter::nameForEncoding(known.value());
        } else {
            prober.feed(start);
            const float sure = prober.confidence();
            if ((sure > 0.5 || (sure > 0.1 && prober.encoding().toLower() == QByteArray(QByteArrayLiteral(`utf-8`)))) && QStringDecoder(prober.encoding().constData()).isValid()) name = prober.encoding().constData();
        }
        puts(name ? name : `UTF-8`);
    }
}
";
    let folder = place("guess")?;
    fs::write(folder.join("guess.cpp"), SOURCE.replace('`', "\""))?;
    let flags = String::from_utf8(Command::new("pkg-config").args(["--cflags", "Qt6Core"]).output()?.stdout)?;
    let built = Command::new("g++").args(["-O1", "-fPIC", "-I/usr/include/KF6/KCodecs", "-o"]).arg(folder.join("guess")).arg(folder.join("guess.cpp")).args(flags.split_whitespace()).args(["-l:libKF6Codecs.so.6", "-lQt6Core"]).status()?;
    ensure!(built.success(), "g++");
    Ok(folder.join("guess"))
}

/// Which encoding KDE's takes for a text. It's its own way to find out, with its library.
fn guesses(files: &[PathBuf]) -> Result<Vec<String>> {
    // Several tests ask it at the same time, so it's made once for all of them.
    static PROBER: LazyLock<Result<PathBuf, String>> = LazyLock::new(|| prober().map_err(|e| format!("{e:#}")));
    let done = Command::new(PROBER.as_ref().map_err(|e| anyhow!("KDE's prober: {e}"))?).args(files).output()?;
    ensure!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    Ok(String::from_utf8(done.stdout)?.lines().map(str::to_lowercase).collect())
}

/// Takes out files whose encoding KDE's gets wrong, and says how many there were.
fn without_wrong_guesses(files: &mut Vec<PathBuf>) -> Result<usize> {
    let count = files.len();
    let guesses = guesses(files)?;
    ensure!(guesses.len() == count, "{} guesses for {count} files", guesses.len());
    let mut all = guesses.into_iter();
    files.retain(|path| {
        let guess = all.next().unwrap_or_default();
        let is_good = !fs::read(path).is_ok_and(|b| std::str::from_utf8(&b).is_ok() && b.iter().all(|b| *b >= b' ' || b"\t\n\r\x0c".contains(b))) || guess == "utf-8";
        if !is_good {
            _ = fs::remove_file(path);
        }
        is_good
    });
    Ok(count - files.len())
}

/// Something that happens to files: lost ends, bytes that are others, parts that are gone, twice, or zero
fn damaged(random: &mut Random, mut bytes: Vec<u8>) -> Vec<u8> {
    for _ in 0..=random.below(3) {
        let size = bytes.len() as u64;
        let at = random.below(size) as usize;
        let end = (at + random.below(size / 4 + 2) as usize).min(bytes.len());
        match random.below(7) {
            0 => bytes.truncate(at),
            1 => drop(bytes.drain(at..end)),
            2 => bytes[at..end].fill(0),
            3 => {
                let part = bytes[at..end].to_vec();
                bytes.splice(at..at, part);
            }
            4 => drop(bytes.splice(at..at, (0..random.below(9)).map(|_| random.below(256) as u8).collect::<Vec<_>>())),
            _ => for _ in 0..=random.below(4) {
                let at = random.below(size.min(bytes.len() as u64)) as usize;
                if let Some(byte) = bytes.get_mut(at) {
                    *byte = if random.below(2) == 0 { *byte ^ (1 << random.below(8)) } else { random.one(b"<>&\"'/ \n\0\xff;=-]") };
                }
            },
        }
    }
    bytes
}

/// The same with a part of a document that is packed. Its sums are right.
fn damaged_inside(random: &mut Random, bytes: &[u8]) -> Result<Vec<u8>> {
    let file = zip::tests::file(bytes);
    let read = || {
        let zip = zip::Zip::open(&file)?;
        zip.names().map(|name| Ok((name.to_owned(), zip.read(name)?.unwrap_or_default()))).collect::<Result<Vec<_>, found::Stop>>()
    };
    let Ok(mut members) = read() else { return Ok(damaged(random, bytes.to_vec())) };
    let at = random.below(members.len() as u64) as usize;
    if random.below(8) == 0 {
        members.remove(at);
    } else {
        members[at].1 = damaged(random, std::mem::take(&mut members[at].1));
    }
    Ok(zip::tests::zip(&members.iter().map(|(name, bytes)| (&**name, &**bytes, name != "mimetype", false)).collect::<Vec<_>>()))
}

fn count(done: &Done) -> usize { done.index.keys().filter(|k| k.0 == "positiondb").count() }

/// Every kind of document that ours reads
#[test]
#[ignore = "needs KDE's program"]
fn same_contents() -> Result<()> {
    let only = std::env::var("KIND").unwrap_or_default();
    let many: u64 = std::env::var("MANY").ok().and_then(|m| m.parse().ok()).unwrap_or(200);
    let mut wrong = Vec::new();
    for (name, make) in KINDS.iter().filter(|k| only.is_empty() || only == k.0) {
        let mut random = Random(name.bytes().fold(77, |all, b| all * 31 + u64::from(b)));
        let (mut open, mut guessed) = (0, 0);
        let case = Case::new(&format!("contents-{name}"), EVERYTHING, |home| {
            let mut files = Vec::new();
            for i in 0..many {
                let (ending, bytes) = make(&mut random);
                if *name == "table" && !is_closed(&bytes) {
                    open += 1;
                    continue;
                }
                let path = home.join(format!("{i:04}{}{ending}", if ending.is_empty() { "" } else { "." }));
                fs::write(&path, bytes)?;
                files.push(path);
            }
            guessed = without_wrong_guesses(&mut files.iter().filter(|_| matches!(*name, "text" | "table")).cloned().collect())?;
            Ok(())
        })?;
        let reader = Reader::start(&case.world)?;
        let mut ours = BTreeMap::<char, usize>::new();
        for (_, path) in &case.files {
            let answer = char::from(reader.ask(Path::new(path))?);
            if let Ok(folder) = std::env::var("KEEP") {
                fs::copy(path, Path::new(&folder).join(Path::new(path).file_name().unwrap_or_default()))?;
            }
            *ours.entry(answer).or_default() += 1;
        }
        let read = ours.get(&'F').copied().unwrap_or(0);
        match case.compare(&case.ids(), true) {
            Ok([kde, done]) => println!("{name}: {} files, {read} of them ours has read itself, {} different words. {open} tables were open, {guessed} texts KDE's takes for another encoding. {:.1} s and {:.1} s", case.files.len(), count(&done), kde.cost[0], done.cost[0]),
            Err(e) => {
                println!("{name}: {e:#}");
                wrong.push(*name);
            }
        }
        // Otherwise KDE's would be next to itself.
        ensure!(read * 3 > case.files.len(), "{name}: ours reads only {read} of {}: {ours:?}", case.files.len());
    }
    ensure!(wrong.is_empty(), "{wrong:?} differ");
    Ok(())
}

/// Short notes. KDE's takes some of them for UTF-16, and nobody finds those. Ours has the words of all.
#[test]
#[ignore = "needs KDE's program"]
fn wrong_guesses() -> Result<()> {
    let words = ["cat", "milk", "dog", "holiday", "one", "two", "three", "old", "bread", "2024", "report", "call"];
    let mut random = Random(5);
    let mut notes = BTreeMap::new();
    let case = Case::new("guesses", "", |home| {
        for i in 0..400 {
            let note: Vec<&str> = (0..random.below(9) + 2).map(|_| random.one(&words)).collect();
            let path = home.join(format!("{i:03}.txt"));
            fs::write(&path, note.join(" ") + random.one(&["", "\n"]))?;
            notes.insert(path.to_string_lossy().into_owned(), note);
        }
        Ok(())
    })?;
    let missing = [0, 1].map(|which| -> Result<usize> {
        let done = case.run(which, &case.ids(), true, Duration::from_mins(5))?;
        ensure!(done.code == Some(0), "it ended with {:?}: {}", done.code, done.log);
        let has_all = |(id, path): &&(super::index::Id, String)| done.index.get(&("docterms", id.to_ne_bytes().to_vec())).is_some_and(|terms| {
            let terms: Vec<&[u8]> = terms[0].split(|b| *b == 0).collect();
            notes[path].iter().all(|word| terms.contains(&word.as_bytes()))
        });
        Ok(case.files.iter().filter(|file| !has_all(file)).count())
    });
    let [kde, ours] = missing;
    let (kde, ours) = (kde?, ours?);
    println!("Of {} short notes, KDE's doesn't have the words of {kde}, and ours of {ours}.", case.files.len());
    ensure!(ours == 0 && kde > 0, "KDE's guesses otherwise now, or ours is wrong");
    Ok(())
}

/// Files that somebody has damaged, or made to do damage. What KDE's says about one, ours says, too. Where KDE's crashes or
/// never comes to an end, ours goes on, and gives up only that file.
#[test]
#[ignore = "needs KDE's program"]
fn damaged_files() -> Result<()> {
    let many: u64 = std::env::var("MANY").ok().and_then(|m| m.parse().ok()).unwrap_or(60);
    let mut random = Random(std::env::var("SEED").ok().and_then(|m| m.parse().ok()).unwrap_or(4));
    let case = Case::new("damaged", EVERYTHING, |home| {
        super::extractor::media(home)?;
        let media: Vec<(String, Vec<u8>)> = fs::read_dir(home)?.map(|f| f.and_then(|f| Ok((f.file_name().to_string_lossy().into_owned(), fs::read(f.path())?)))).collect::<Result<_, _>>()?;
        let mut files = Vec::new();
        for i in 0..many {
            for (kind, make) in KINDS {
                let (ending, bytes) = make(&mut random);
                let bytes = if random.below(3) == 0 { damaged(&mut random, bytes) } else { damaged_inside(&mut random, &bytes)? };
                files.push((home.join(format!("{kind} {i:03}{}{ending}", if ending.is_empty() { "" } else { "." })), bytes));
            }
        }
        for i in 0..many * 2 {
            let (name, bytes) = random.one(&media);
            files.push((home.join(format!("{i:03} {name}")), damaged(&mut random, bytes)));
        }
        files.iter().try_for_each(|(path, bytes)| fs::write(path, bytes))?;
        println!("KDE's takes {} of these for texts in another encoding.", without_wrong_guesses(&mut files.into_iter().map(|f| f.0).collect())?);
        Ok(())
    })?;
    let ours = case.run(1, &case.ids(), true, Duration::from_mins(30))?;
    ensure!(ours.code == Some(0), "ours ended with {:?}: {}", ours.code, ours.log);
    // KDE's stops at the first one that it can't stand, and has to begin anew without it.
    let (mut left, mut crashed, mut hung) = (case.ids(), Vec::new(), Vec::new());
    let kde = loop {
        let done = case.run(0, &left, true, Duration::from_secs(20))?;
        if done.code == Some(0) {
            break done;
        }
        let guilty = done.said.iter().find(|(_, said)| *said == "S").map(|(path, _)| path.clone()).with_context(|| format!("KDE's ended with {:?}: {}", done.code, done.log))?;
        left.retain(|id| !case.files.iter().any(|(i, path)| i == id && *path == guilty));
        println!("KDE's {} with {guilty}. Ours says {:?}.", if done.was_stopped { "hangs" } else { "crashes" }, ours.said.get(&guilty));
        if done.was_stopped { hung.push(guilty) } else { crashed.push(guilty) }
    };
    let answers = ours.said.values().fold(BTreeMap::<&str, usize>::new(), |mut all, said| {
        *all.entry(said).or_default() += 1;
        all
    });
    println!("{} files. KDE's crashed with {} and hung with {}. Ours: {answers:?}", case.files.len(), crashed.len(), hung.len());
    ensure!(ours.said.len() == case.files.len(), "ours has forgotten {} files", case.files.len() - ours.said.len());
    case.check_without(&[kde, ours], &[crashed, hung].concat())
}

/// Time and memory, one after the other, for what people have: many texts, documents, and files that only KDE's can read
#[test]
#[ignore = "needs KDE's program"]
fn reading_cost() -> Result<()> {
    let words = |random: &mut Random, count: u64| (0..count).map(|_| random.one(&WORDS[..40]).to_owned() + random.one(&[" ", " ", " ", ". ", "\n"])).collect::<String>();
    let texts: &dyn Fn(&Path, &mut Random) -> Result<()> = &|home, random| (0..2000).try_for_each(|i| Ok(fs::write(home.join(format!("{i}.{}", random.one(&["txt", "md", "c", "html"]))), { let count = random.below(2000); words(random, count) })?));
    let documents: &dyn Fn(&Path, &mut Random) -> Result<()> = &|home, random| (0..1000).try_for_each(|i| {
        let (ending, bytes) = if i % 2 == 0 { open_document(random) } else { office_document(random) };
        Ok(fs::write(home.join(format!("{i}.{ending}")), bytes)?)
    });
    let mixed: &dyn Fn(&Path, &mut Random) -> Result<()> = &|home, _| {
        super::extractor::media(home)?;
        let all: Vec<_> = fs::read_dir(home)?.collect::<Result<_, _>>()?;
        (0..20).try_for_each(|i| all.iter().try_for_each(|f| Ok(fs::copy(f.path(), home.join(format!("{i} {}", f.file_name().to_string_lossy()))).map(drop)?)))
    };
    let large: &dyn Fn(&Path, &mut Random) -> Result<()> = &|home, random| (0..4).try_for_each(|i| Ok(fs::write(home.join(format!("{i}.txt")), words(random, 700_000))?));
    for (number, (name, fill)) in [("texts", texts), ("documents", documents), ("photos, music, films and PDF", mixed), ("long texts", large)].into_iter().enumerate() {
        let case = Case::new(&format!("reading-cost-{number}"), EVERYTHING, |home| fill(home, &mut Random(3)))?;
        for which in [0, 1, 0, 1] {
            let done = case.run(which, &case.ids(), true, Duration::from_mins(5))?;
            ensure!(done.code == Some(0), "{:?}", done.code);
            let [time, work, memory] = done.cost;
            println!("{} {name}, {}: {time:.2} s, {work:.0} ms of the processor, {memory:.1} MB", case.files.len(), ["KDE's", "ours"][which]);
        }
    }
    Ok(())
}

/// Files that nobody has made for this: some of every kind that the system has
#[test]
#[ignore = "needs KDE's program"]
fn files_of_the_system() -> Result<()> {
    let many: usize = std::env::var("MANY").ok().and_then(|m| m.parse().ok()).unwrap_or(12);
    let (mut kinds, mut guessed) = (0, 0);
    let case = Case::new("system", EVERYTHING, |home| {
        let list = Command::new("find").args(["/usr/share", "/usr/lib", "/usr/include", "/etc", "-type", "f", "-size", "-600k", "-readable"]).stdin(Stdio::null()).output()?;
        let mut all = BTreeMap::<String, Vec<&str>>::new();
        let list = String::from_utf8_lossy(&list.stdout);
        for path in list.lines() {
            let name = path.rsplit('/').next().unwrap_or_default();
            let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending);
            // Libraries and programs are for nobody, and take long.
            if ending.len() < 9 && !["so", "a", "o", "qm", "mo", "pyc", "ko", "zst"].contains(&ending) && !ending.starts_with(|c: char| c.is_ascii_digit()) {
                all.entry(ending.to_lowercase()).or_default().push(path);
            }
        }
        kinds = all.len();
        let (mut random, mut files) = (Random(11), Vec::new());
        for (ending, paths) in &mut all {
            for i in 0..many.min(paths.len()) {
                let path = paths.swap_remove(random.below(paths.len() as u64) as usize);
                let to = home.join(format!("{ending} {i} {}", path.rsplit('/').next().unwrap_or_default()));
                fs::copy(path, &to)?;
                files.push(to);
            }
        }
        guessed = without_wrong_guesses(&mut files)?;
        Ok(())
    })?;
    let reader = Reader::start(&case.world)?;
    let mut ours = BTreeMap::<String, [usize; 2]>::new();
    for (_, path) in &case.files {
        let answer = reader.ask(Path::new(path))?;
        let name = path.rsplit('/').next().unwrap_or_default().split(' ').next().unwrap_or_default();
        ours.entry(name.to_owned()).or_default()[usize::from(answer != b'F')] += 1;
    }
    let theirs: Vec<_> = ours.iter().filter(|(_, count)| count[1] > 0).map(|(ending, [ours, theirs])| format!("{ending} {theirs} of {}", ours + theirs)).collect();
    println!("{} files with {kinds} endings. Ours hands on {}: {}. KDE's takes {guessed} texts for another encoding.", case.files.len(), ours.values().map(|c| c[1]).sum::<usize>(), theirs.join(", "));
    let [kde, done] = case.compare(&case.ids(), true)?;
    println!("{} different words, {:.1} s and {:.1} s, {:.0} ms and {:.0} ms of the processor", count(&done), kde.cost[0], done.cost[0], kde.cost[1], done.cost[1]);
    Ok(())
}
