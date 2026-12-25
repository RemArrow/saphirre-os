// SPDX-FileCopyrightText: 2018 Kai Uwe Broulik <kde@privat.broulik.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.1-or-later

//! GTK menus come without icons. The names of their actions tell what most entries do.

const ICONS: &[(&str, &[&str])] = &[
    ("document-new", &["new", "image-new", "adddirect", "filenew"]),
    ("window-new", &["new-window", "newwindow", "yelp-window-new"]),
    ("tab-new", &["new-tab"]),
    ("document-open", &["open"]),
    ("document-open-remote", &["open-location", "openremote"]),
    ("document-save", &["save"]),
    ("document-save-as", &["save-as", "saveas"]),
    ("document-save-all", &["save-all", "saveall"]),
    ("document-import", &["import"]),
    ("document-export", &["export", "exportto"]),
    ("viewpdf", &["exporttopdf"]),
    ("text-html", &["webhtml", "private:factory/swriter/web"]),
    ("document-print-preview", &["printpreview", "print-preview"]),
    ("document-print", &["print", "print-gtk"]),
    ("mail-message-new", &["mail-image", "sendmail"]),
    ("preferences-system-bluetooth", &["sendviabluetooth"]),
    ("document-properties", &["document-properties"]),
    ("document-close", &["close", "closedoc", "close-all", "closeall"]),
    ("window-close", &["closewin"]),
    ("application-exit", &["quit"]),
    ("edit-undo", &["undo"]),
    ("edit-redo", &["redo"]),
    ("document-revert", &["revert"]),
    ("edit-cut", &["cut"]),
    ("edit-copy", &["copy"]),
    ("edit-paste", &["paste"]),
    ("edit-duplicate", &["duplicate"]),
    ("settings-configure", &["preferences", "optionstreedialog"]),
    ("configure-shortcuts", &["keyboard-shortcuts"]),
    ("view-fullscreen", &["fullscreen"]),
    ("edit-find", &["find", "searchfind"]),
    ("edit-find-replace", &["replace", "searchreplace", "searchdialog", "find-replace"]),
    ("edit-select-all", &["select-all", "selectall"]),
    ("edit-select-invert", &["select-none", "select-invert", "invert-selection"]),
    ("tools-check-spelling", &["check-spelling"]),
    ("set-language", &["set-language"]),
    ("zoom-in", &["increasesize", "zoom-in"]),
    ("zoom-out", &["decreasesize", "zoom-out"]),
    ("zoom-fit-best", &["zoomfit", "zoom-fit-in"]),
    ("show-guides", &["show-guides"]),
    ("show-grid", &["show-grid"]),
    ("object-rotate-right", &["rotateclockwise"]),
    ("object-rotate-left", &["rotatecounterclockwise"]),
    ("object-flip-horizontal", &["fliphorizontally", "image-flip-horizontal", "flip"]),
    ("object-flip-vertical", &["flipvertically", "image-flip-vertical"]),
    ("transform-scale", &["image-scale", "scale"]),
    ("format-text-bold", &["bold"]),
    ("format-text-italic", &["italic"]),
    ("format-text-underline", &["underline"]),
    ("format-text-strikethrough", &["strikeout"]),
    ("format-text-superscript", &["superscript"]),
    ("format-text-subscript", &["subscript"]),
    ("format-font-size-more", &[".uno:Grow", "yelp-application-larger-text"]),
    ("format-font-size-less", &[".uno:Shrink", "yelp-application-smaller-text"]),
    ("format-justify-left", &["alignleft"]),
    ("format-justify-center", &["alignhorizontalcenter"]),
    ("format-justify-right", &["alignright"]),
    ("format-justify-fill", &["alignjustified"]),
    ("format-indent-more", &["incrementindent"]),
    ("format-indent-less", &["decrementindent"]),
    ("format-list-unordered", &["defaultbullet"]),
    ("format-list-ordered", &["defaultnumbering"]),
    ("view-sort-ascending", &["sortascending"]),
    ("view-sort-descending", &["sortdescending"]),
    ("tools-wizard", &["autopilotmenu"]),
    ("layer-new", &["layers-new"]),
    ("layer-duplicate", &["layers-duplicate"]),
    ("layer-delete", &["layers-delete"]),
    ("anchor", &["layers-anchor"]),
    ("media-playback-start", &["slideshow", "playvideo"]),
    ("tag-new", &["addtags"]),
    ("appointment-new", &["newevent"]),
    ("go-previous", &["previous-document", "prevphoto"]),
    ("go-next", &["next-document", "nextphoto"]),
    ("redeyes", &["redeye"]),
    ("transform-crop", &["crop"]),
    ("transform-move", &["move"]),
    ("transform-rotate", &["rotate"]),
    ("transform-shear", &["shear"]),
    ("flag-red", &["flag"]),
    ("measure", &["tools-measure"]),
    ("draw-text", &["tools-text"]),
    ("color-picker", &["tools-color-picker"]),
    ("draw-brush", &["tools-paintbrush"]),
    ("draw-eraser", &["tools-eraser"]),
    ("help-contents", &["help", "helpindex", "contents", "helpcontents"]),
    ("help-whatsthis", &["context-help", "extendedhelp"]),
    ("tools-report-bug", &["helpreportproblem", "sendfeedback"]),
    ("help-about", &["about"]),
    ("trash-empty", &["emptytrash"]),
    ("user-trash-symbolic", &["movetotrash"]),
    ("application-vnd.oasis.opendocument.text", &["private:factory/swriter"]),
    ("application-vnd.oasis.opendocument.spreadsheet", &["private:factory/scalc"]),
    ("application-vnd.oasis.opendocument.presentation", &["private:factory/simpress"]),
    ("application-vnd.oasis.opendocument.graphics", &["private:factory/sdraw"]),
    ("application-vnd.oasis.opendocument.formula", &["private:factory/smath"]),
];

/// GIMP and others with appmenu-gtk-module.
const PLACES: [&str; 11] = ["file-", "edit-", "view-", "image-", "layers-", "colors-", "tools-", "plug-in-", "windows-", "dialogs-", "help-"];
/// Pluma.
const JOINED: [&str; 4] = ["file", "edit", "view", "help"];

fn known(action: &str) -> Option<&'static str> { ICONS.iter().find(|(_, actions)| actions.contains(&action)).map(|(icon, _)| *icon) }

fn without<'a>(action: &'a str, starts: &[&str]) -> &'a str { starts.iter().find_map(|s| action.strip_prefix(s)).unwrap_or(action) }

/// appmenu-gtk-module makes actions from labels, with a hyphen for everything that isn't a letter: "P-references---".
fn without_hyphens(action: &str) -> String {
    let mut all = String::new();
    for c in action.chars() {
        if c != '-' || !all.ends_with('-') {
            all.push(c);
        }
    }
    let all = all.strip_prefix('-').unwrap_or(&all);
    let all = all.strip_suffix('-').unwrap_or(all);
    let mut next = all.chars().skip(1);
    all.chars().filter(|c| !(next.next().is_some_and(|n| n.is_ascii_lowercase()) && *c == '-')).collect()
}

pub fn icon(action: &str) -> Option<&'static str> {
    // Some come with arguments that don't matter: "?slot=123".
    let action = action.split('?').next().unwrap_or_default();
    if let Some(icon) = known(action) {
        return Some(icon);
    }
    let action = match action.split_once('.') {
        Some(("unity", name)) => without_hyphens(name),
        Some((_, name)) => name.into(),
        None => action.into(),
    };
    if let Some(icon) = known(&action) {
        return Some(icon);
    }
    // LibreOffice. Its "Open" is always called "OpenFrom", and then the program's name.
    let action = without(without(&action, &["dup:1:"]), &[".uno:"]);
    let action = if action.starts_with("OpenFrom") { "Open" } else { action };
    if let Some(icon) = known(action) {
        return Some(icon);
    }
    let action = without(action, &["Common"]);
    if let Some(icon) = known(action) {
        return Some(icon);
    }
    let action = without(action, &PLACES);
    if let Some(icon) = known(action) {
        return Some(icon);
    }
    let action = action.to_lowercase();
    known(&action).or_else(|| known(without(&action, &JOINED)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        for (action, expected) in [
            ("app.quit", Some("application-exit")),
            ("unity.-P-references---", Some("settings-configure")),
            ("unity.-Save-As-", Some("document-save-as")),
            ("unity.-Q-uit-", Some("application-exit")),
            ("win..uno:Undo?Undo:string=x", Some("edit-undo")),
            ("win..uno:OpenFromWriter", Some("document-open")),
            ("unity.-.uno:Grow", Some("format-font-size-more")),
            ("win.CommonPaste", Some("edit-paste")),
            ("win.edit-copy", Some("edit-copy")),
            ("win.FileSaveAs", Some("document-save-as")),
            ("private:factory/scalc?slot=5500", Some("application-vnd.oasis.opendocument.spreadsheet")),
            ("", None),
            ("something", None),
        ] {
            assert_eq!(icon(action), expected, "{action}");
        }
    }
}
