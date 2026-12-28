// SPDX-FileCopyrightText: 2013 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the driver can do, going by its version and its list of extensions, and how to ask it for a context.
use crate::text::Version;

/// Names with spaces between them, as OpenGL and EGL list what they can do besides the standard.
#[derive(Clone, Copy, Debug)]
pub struct Extensions<'a>(pub &'a [u8]);

impl Extensions<'_> {
    pub fn has(&self, name: &str) -> bool { self.0.split(|byte| *byte == b' ').any(|other| other == name.as_bytes()) }
    fn any(&self, names: &[&str]) -> bool { names.iter().any(|name| self.has(name)) }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Features {
    pub timer_queries: bool,
    pub texture_storage: bool,
    pub texture_swizzle: bool,
    pub argb32_textures: bool,
    pub rg_textures: bool,
    pub deep_textures: bool,
    pub blits: bool,
    pub packed_depth_stencil: bool,
    pub depth_24_bits: bool,
    pub map_buffer_range: bool,
    pub buffer_storage: bool,
    pub sync_fences: bool,
    pub indexed_quads: bool,
    pub pack_invert: bool,
    /// Everything is there that we can't do without.
    pub is_enough: bool,
}

impl Features {
    pub fn new(version: Version, extensions: Extensions) -> Features {
        let is_new = version.major >= 3;
        let any = |names: &[&str]| extensions.any(names);
        let map_buffer_range = is_new || any(&["GL_EXT_map_buffer_range", "GL_ARB_map_buffer_range"]);
        Features {
            // They are never a part of the standard, but only since 3.0 their functions have names without EXT.
            timer_queries: is_new && any(&["GL_EXT_disjoint_timer_query"]),
            texture_storage: is_new || any(&["GL_EXT_texture_storage"]),
            texture_swizzle: is_new,
            argb32_textures: any(&["GL_EXT_texture_format_BGRA8888"]),
            rg_textures: is_new || any(&["GL_ARB_texture_rg", "GL_EXT_texture_rg"]),
            deep_textures: any(&["GL_EXT_texture_norm16"]),
            blits: is_new,
            packed_depth_stencil: is_new || any(&["GL_OES_packed_depth_stencil", "GL_ARB_framebuffer_object", "GL_EXT_packed_depth_stencil"]),
            depth_24_bits: is_new || any(&["GL_OES_depth24"]),
            map_buffer_range,
            buffer_storage: any(&["GL_ARB_buffer_storage", "GL_EXT_buffer_storage"]),
            sync_fences: is_new,
            indexed_quads: is_new && map_buffer_range && any(&["GL_OES_draw_elements_base_vertex"]),
            pack_invert: any(&["GL_MESA_pack_invert"]),
            is_enough: (is_new || any(&["GL_OES_texture_3D"])) && any(&["GL_EXT_unpack_subimage"]) && any(&["GL_EXT_read_format_bgra"]),
        }
    }
}

/// What a context should be like.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wish {
    /// Survives a reset of the graphics card, and tells us.
    pub is_robust: bool,
    /// Also tells us when the memory of the graphics card was lost, for example after the computer slept.
    pub tells_lost_memory: bool,
    /// Goes before everything else that is drawn.
    pub is_realtime: bool,
    pub is_important: bool,
}

/// Contexts that EGL may know how to make, the best one first. The last one always works if any does.
pub fn wishes(extensions: Extensions) -> impl Iterator<Item = Wish> {
    let is_robust = extensions.has("EGL_KHR_create_context") && extensions.has("EGL_EXT_create_context_robustness");
    let has_priority = extensions.has("EGL_IMG_context_priority");
    let (has_realtime, has_lost_memory) = (extensions.has("EGL_NV_context_priority_realtime"), extensions.has("EGL_NV_robustness_video_memory_purge"));

    let plain = Wish::default();
    let robust = Wish { is_robust, ..plain };
    let best = Wish { tells_lost_memory: true, ..robust };
    let prior = move |wish: Wish, may: bool| {
        let realtime = Wish { is_realtime: true, ..wish };
        let important = Wish { is_important: true, ..wish };
        [(may && has_priority && has_realtime).then_some(realtime), (may && has_priority).then_some(important)]
    };
    let all = [prior(best, is_robust && has_lost_memory), prior(robust, is_robust), [is_robust.then_some(robust), None], prior(plain, true), [Some(plain), None]];
    all.into_iter().flatten().flatten()
}

// EGL's numbers
const NONE: i32 = 0x3038;
const CLIENT_VERSION: i32 = 0x3098;
const ROBUST_ACCESS: i32 = 0x30bf;
const RESET_STRATEGY: i32 = 0x3138;
const LOSE_CONTEXT: i32 = 0x31bf;
const TELL_LOST_MEMORY: i32 = 0x334c;
const PRIORITY: i32 = 0x3100;
const PRIORITY_HIGH: i32 = 0x3101;
const PRIORITY_REALTIME: i32 = 0x3357;

/// How EGL wants to hear it: names, each with a value after it, and an end.
pub fn attributes(wish: &Wish, major_version: i32) -> Vec<i32> {
    let mut all = vec![CLIENT_VERSION, major_version];
    if wish.is_robust {
        all.extend([ROBUST_ACCESS, 1, RESET_STRATEGY, LOSE_CONTEXT]);
        if wish.tells_lost_memory {
            all.extend([TELL_LOST_MEMORY, 1]);
        }
    }
    if wish.is_realtime {
        all.extend([PRIORITY, PRIORITY_REALTIME]);
    } else if wish.is_important {
        all.extend([PRIORITY, PRIORITY_HIGH]);
    }
    all.push(NONE);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEW: Version = Version { major: 3, minor: 0, patch: 0 };
    const OLD: Version = Version { major: 2, minor: 9, patch: 9 };

    #[test]
    fn names_between_spaces() {
        let extensions = Extensions(b" GL_a  GL_bc GL_d");
        assert!(extensions.has("GL_a") && extensions.has("GL_bc") && extensions.has("GL_d") && !extensions.has("GL_b") && !extensions.has("GL_bc GL_d"));
        assert!(!Extensions(b"").has("GL_a"));
    }

    #[test]
    fn features() {
        let new = Features::new(NEW, Extensions(b"GL_EXT_unpack_subimage GL_EXT_read_format_bgra"));
        assert!(new.is_enough && new.blits && new.sync_fences && new.map_buffer_range && !new.timer_queries && !new.indexed_quads && !new.buffer_storage);
        assert_eq!(Features::new(OLD, Extensions(b"GL_EXT_disjoint_timer_query GL_OES_draw_elements_base_vertex GL_EXT_unpack_subimage GL_EXT_read_format_bgra")), Features::default());
        let old = Features::new(OLD, Extensions(b"GL_OES_texture_3D GL_EXT_read_format_bgra GL_EXT_unpack_subimage GL_OES_depth24 GL_ARB_map_buffer_range"));
        assert_eq!(old, Features { is_enough: true, depth_24_bits: true, map_buffer_range: true, ..Features::default() });
    }

    #[test]
    fn contexts() {
        let all = |extensions: &str| wishes(Extensions(extensions.as_bytes())).collect::<Vec<_>>();
        let plain = Wish::default();
        assert_eq!(all("EGL_KHR_create_context EGL_NV_context_priority_realtime EGL_NV_robustness_video_memory_purge"), [plain]);
        assert_eq!(all("EGL_IMG_context_priority"), [Wish { is_important: true, ..plain }, plain]);
        let best = all("EGL_KHR_create_context EGL_EXT_create_context_robustness EGL_IMG_context_priority EGL_NV_context_priority_realtime EGL_NV_robustness_video_memory_purge");
        assert_eq!(best.len(), 8);
        assert_eq!(best[0], Wish { is_robust: true, tells_lost_memory: true, is_realtime: true, is_important: false });
        assert_eq!(best[3], Wish { is_robust: true, is_important: true, ..plain });
        assert_eq!(attributes(&best[0], 2), [CLIENT_VERSION, 2, ROBUST_ACCESS, 1, RESET_STRATEGY, LOSE_CONTEXT, TELL_LOST_MEMORY, 1, PRIORITY, PRIORITY_REALTIME, NONE]);
        // Without the rest, nobody asks for this.
        assert_eq!(attributes(&Wish { tells_lost_memory: true, is_important: true, ..plain }, 3), [CLIENT_VERSION, 3, PRIORITY, PRIORITY_HIGH, NONE]);
    }
}
