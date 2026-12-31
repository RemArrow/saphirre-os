// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What stays of a text with tags in it: KDE's class for notifications next to ours.
use super::*;

const PIECES: [&str; 62] = [
    "a", "Hello", " ", "  ", "\n", "\t", "<b>", "</b>", "<i>", "</i>", "<u>", "</u>", "<br>", "<br/>", "</br>", "<br />", "<p>", "</p>", "<table>", "</table>", "<li>", "</li>", "<html>", "</html>", "<a href=\"http://a.b/?c=1&amp;d=2\">", "<a href='x'>", "</a>", "<img src=\"file:///run/picture.png\"/>",
    "<img src='http://a.b/c.png' alt='A \"b\"'/>", "<img src=\"/run/picture.png\" alt=\"x\"/>", "<script>", "</script>", "<", ">", "&", "\"", "'", "&amp;", "&lt;", "&gt;", "&quot;", "&apos;", "&nbsp;", "&#65;", "&#x42;", "&#xZZ;", "&#0;", "&#10;", "&#160;", "&foo;", "&&", ";",
    "é", "漢字", "🙂", "\u{a0}", "\u{2028}", "</", "/>", "<B>", "<!-- x -->", "]]>",
];

fn text(random: &mut Random) -> String { (0..random.below(9)).map(|_| random.one(&PIECES)).collect() }

/// How the two may write the same thing: KDE's puts what is left into a page of its own, and writes letters that ours
/// writes as numbers.
pub fn page(text: &str) -> String {
    let inside = text.strip_prefix("<?xml version=\"1.0\"?><html").and_then(|t| t.trim_end_matches('\n').strip_suffix('>'));
    let text = inside.map_or(text, |t| if t == "/" { "" } else { t.strip_suffix("</html").and_then(|t| t.strip_prefix('>')).unwrap_or(t) });
    let mut parts = text.split("&#");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let letter = part.split_once(';').and_then(|(n, rest)| Some((char::from_u32(n.parse().ok()?)?, rest)));
        out += &letter.map_or_else(|| format!("&#{part}"), |(c, rest)| format!("{c}{rest}"));
    }
    let text = out;
    let words: Vec<_> = text.split([' ', '\t', '\n']).filter(|w| !w.is_empty()).collect();
    let mut text = words.join(" ");
    loop {
        let next = text.replace("<br/> ", "<br/>").replace(" <br/>", "<br/>").replace("<br/><br/>", "<br/>").replace("> </", "></");
        if next == text {
            return text.trim_matches(' ').into();
        }
        text = next;
    }
}

#[test]
#[ignore = "only next to KDE's: tests/services/compare.sh notices"]
fn same_texts() -> Result<()> {
    hurry();
    fs::write("/run/picture.png", "x")?;
    let [mut kde, mut ours] = [Side::new(false, &|_| Ok(()))?, Side::new(true, &|_| Ok(()))?];
    // Of notifications, one program can't send that many. What a job says is cleaned in the same way.
    ours.programs.push(Program::new(&ours.world)?);
    let answer = ours.programs[0].call([SERVICE, "/JobViewServer", "org.kde.JobViewServerV2"], "requestView", &("", 0, BTreeMap::from([("immediate", Value::from(true)), ("title", "x".into())])))?.1;
    let job: zbus::zvariant::OwnedObjectPath = answer.body().deserialize()?;
    let mut random = random(0);
    let clean = |kde: &mut Side, text: &str| -> Result<String> { Ok(kde.eye.call(["test.Panel", "/Panel", ""], "Clean", &text)?.1.body().deserialize()?) };
    let mut wrong = 0;
    const ROUNDS: usize = 20_000;
    for _ in 0..ROUNDS {
        let text = text(&mut random);
        ours.programs[0].call([SERVICE, &job, "org.kde.JobViewV3"], "update", &BTreeMap::from([("infoMessage", Value::from(&*text))]))?;
        let mine = ours.rows()?["job 1"]["infoMessage"].as_str().context("no text")?.to_owned();
        // What ours hands on is what KDE's makes of the text, and stays the same when the panel looks at it again.
        let (theirs, again) = (clean(&mut kde, &text)?, clean(&mut kde, &mine)?);
        if page(&theirs) != page(&again) || page(&mine) != page(&again) {
            wrong += 1;
            if wrong <= 25 {
                eprintln!("{text:?}\n  KDE's {:?}\n  ours  {mine:?}\n  again {:?}", page(&theirs), page(&again));
            }
        }
    }
    ensure!(wrong == 0, "{wrong} of {ROUNDS} texts differ");
    eprintln!("{ROUNDS} texts");
    Ok(())
}
