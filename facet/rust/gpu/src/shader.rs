// SPDX-FileCopyrightText: 2006-2007 Rivo Laks <rivolaks@hot.ee>
// SPDX-FileCopyrightText: 2010, 2011 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Puts together the programs for the graphics card. They are written for GLSL 1.40, and become what OpenGL ES understands.
use std::fmt::Write;

/// In the order of the bits of KWin's ShaderTrait.
const TRAITS: [&str; 9] = [
    "MAP_TEXTURE",
    "UNIFORM_COLOR",
    "MODULATE",
    "ADJUST_SATURATION",
    "TRANSFORM_COLORSPACE",
    "MAP_EXTERNAL_TEXTURE",
    "MAP_MULTI_PLANE_TEXTURE",
    "ROUNDED_CORNERS",
    "BORDER",
];

/// A file may include another one, but at some point it is a circle.
const DEEPEST: u32 = 10;

const NEW_START: &str = "\
#version 300 es
#extension GL_OES_EGL_image_external : require
precision highp float;
precision highp sampler2D;
precision highp sampler3D;
";

/// Without a version, this is GLSL 1.10, where the precision of samplers can't be set for all of them, functions that compare
/// neighbouring pixels are an extension, and `texture` has another name.
const OLD_START: &str = "\
#extension GL_OES_EGL_image_external : require
#extension GL_OES_standard_derivatives : enable
precision highp float;
#define sampler2D highp sampler2D
#define sampler3D highp sampler3D
vec4 texture(in sampler2D sampler, in vec2 coordinates) {
    return texture2D(sampler, coordinates);
}
";

/// Tells the program which parts of it are wanted.
pub fn defines(traits: u32) -> String {
    TRAITS.iter().enumerate().fold(String::new(), |mut text, (bit, name)| {
        let _ = writeln!(text, "#define TRAIT_{name} {}", traits >> bit & 1);
        text
    })
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    TooDeep = 1,
    /// Whoever looks for the files knows more about it.
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Language {
    /// At least GLSL 3.0
    pub is_new: bool,
    /// Otherwise it is for pixels.
    pub is_for_vertices: bool,
}

/// Gets a line that includes a file, and the name in it.
pub type Find<'a> = dyn FnMut(&[u8], &[u8]) -> Option<Vec<u8>> + 'a;

/// `depth` is how many files include this one.
pub fn prepare(source: &[u8], language: Language, depth: u32, find: &mut Find) -> Result<Vec<u8>, Trouble> {
    if depth >= DEEPEST {
        return Err(Trouble::TooDeep);
    }
    let start = if language.is_new { NEW_START } else { OLD_START };
    let mut text = Vec::with_capacity(start.len() + source.len() + 1);
    if depth == 0 {
        text.extend(start.as_bytes());
    }
    for line in source.split(|byte| *byte == b'\n') {
        if let Some(name) = line.strip_prefix(b"#include \"").filter(|_| line.ends_with(b"\"")) {
            // The only quotation mark may be the first one.
            let file = find(line, name.strip_suffix(b"\"").unwrap_or_default()).ok_or(Trouble::Missing)?;
            text.extend(prepare(&file, language, depth + 1, find)?);
        } else if !line.starts_with(b"#version") {
            let (start, rest) = if language.is_new { ("", line) } else { translated(line, language.is_for_vertices) };
            text.extend(start.as_bytes());
            text.extend(rest);
        }
        text.push(b'\n');
    }
    Ok(text)
}

/// How GLSL 1.10 calls what comes in and goes out.
fn translated(line: &[u8], is_for_vertices: bool) -> (&'static str, &[u8]) {
    match (line.strip_prefix(b"out "), line.strip_prefix(b"in ")) {
        (Some(rest), _) if is_for_vertices => ("varying ", rest),
        // It has a name of its own there, and all our programs call it the same.
        (Some(_), _) => ("#define fragColor gl_FragColor", b""),
        (_, Some(rest)) => (if is_for_vertices { "attribute " } else { "varying " }, rest),
        _ => ("", line),
    }
}

/// One step of a colour profile, as far as it matters here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Other,
    Curves,
    Matrix,
    Table,
}

/// Which step of a profile goes to which part of the program that applies profiles: curves, a matrix, curves, a table with
/// three dimensions and curves, each only if there is one. The last number is how many steps have a place.
pub fn profile_places(steps: impl IntoIterator<Item = Step>) -> ([Option<usize>; 5], usize) {
    const PARTS: [Step; 5] = [Step::Curves, Step::Matrix, Step::Curves, Step::Table, Step::Curves];
    let mut steps = steps.into_iter().enumerate().peekable();
    let places = PARTS.map(|part| steps.next_if(|(_, step)| *step == part).map(|(index, _)| index));
    (places, places.iter().flatten().count())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEW: Language = Language { is_new: true, is_for_vertices: true };
    const OLD: Language = Language { is_new: false, ..NEW };

    fn text(source: &str, language: Language) -> String {
        let text = prepare(source.as_bytes(), language, 1, &mut |line, name| {
            assert_eq!(line.len(), name.len() + 11);
            (name == b"a").then(|| b"in a;\n".to_vec())
        });
        String::from_utf8(text.unwrap()).unwrap()
    }

    #[test]
    fn wanted_parts() {
        let all = defines(1 | 1 << 8 | 1 << 9);
        assert!(all.starts_with("#define TRAIT_MAP_TEXTURE 1\n#define TRAIT_UNIFORM_COLOR 0\n") && all.ends_with("ROUNDED_CORNERS 0\n#define TRAIT_BORDER 1\n"));
        assert_eq!(all.lines().count(), 9);
    }

    #[test]
    fn languages() {
        let source = "#version 140\nin vec2 a;\nout vec2 b;\n in c;";
        assert_eq!(text(source, NEW), "\nin vec2 a;\nout vec2 b;\n in c;\n");
        assert_eq!(text(source, OLD), "\nattribute vec2 a;\nvarying vec2 b;\n in c;\n");
        assert_eq!(text(source, Language { is_for_vertices: false, ..OLD }), "\nvarying vec2 a;\n#define fragColor gl_FragColor\n in c;\n");
        for language in [NEW, OLD] {
            let whole = prepare(b"x", language, 0, &mut |_, _| None).unwrap();
            assert!(whole.ends_with(b"\nx\n") && whole.starts_with(b"#version 300 es\n") == language.is_new);
        }
    }

    #[test]
    fn files_in_files() {
        assert_eq!(text("#include \"a\"\n#include <a>\n#include \"a\" ", OLD), "attribute a;\n\n\n#include <a>\n#include \"a\" \n");
        let mut asked = Vec::new();
        assert_eq!(prepare(b"#include \"", NEW, 0, &mut |_, name| { asked.push(name.to_vec()); None }), Err(Trouble::Missing));
        assert_eq!(asked, [b""]);
        let mut count = 0;
        assert_eq!(prepare(b"#include \"b\"", NEW, 0, &mut |line, _| { count += 1; Some(line.to_vec()) }), Err(Trouble::TooDeep));
        assert_eq!(count, 10);
        assert_eq!(prepare(b"", NEW, u32::MAX, &mut |_, _| None), Err(Trouble::TooDeep));
    }

    #[test]
    fn colour_profiles() {
        use Step::*;
        assert_eq!(profile_places([Curves, Matrix, Curves, Table, Curves]), ([Some(0), Some(1), Some(2), Some(3), Some(4)], 5));
        assert_eq!(profile_places([Curves, Curves]), ([Some(0), None, Some(1), None, None], 2));
        assert_eq!(profile_places([Table, Curves]), ([None, None, None, Some(0), Some(1)], 2));
        assert_eq!(profile_places([Matrix, Other, Curves]), ([None, Some(0), None, None, None], 1));
        assert_eq!(profile_places([]), ([None; 5], 0));
    }
}
