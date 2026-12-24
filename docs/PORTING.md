# Porting a piece of KWin to Rust

`facet/` is KWin 6.8.4. We replace its C++ with Rust in place, one piece at a time. After every piece it is still a complete, working window manager, and KWin's own C++ tests still pass without a change. Read "How Facet is put together" in `docs/DESIGN.md` first.

## What a piece is
Code that decides or computes something: layouts, rules, state machines, parsing, matching, colour and geometry maths. Not worth porting now: code that only passes things between Qt, Wayland, X11 and OpenGL objects.

## How
1. Read the original, its callers and its tests. Write down for yourself what it does in odd cases (empty lists, zero sizes, NaN, negative numbers, rounding, order of equal items).
2. Put the logic into a crate in `facet/rust`, without unsafe code (`#![forbid(unsafe_code)]`), without outside crates and without knowing Qt. Plain data in, plain data out. State that belongs to the logic can live in a Rust struct.
3. Keep the C++ class with the same functions as a thin shell. It gathers the data, calls Rust, and does what comes back. Delete the C++ that Rust replaces; don't leave it behind a switch.
4. The border is `facet/rust/ffi`: C functions in `src/NAME.rs`, declared for C++ in `include/facet/NAME.h`. Both must say the same. Types that cross are `#[repr(C)]` or opaque boxes with a `_free` function. Nothing may panic across the border: the release profile aborts.
5. Headers that other people's effects are compiled against get installed. They must not include `facet/...`. If one has to hold Rust state, use an opaque pointer. Don't change the layout or the functions of exported classes.
6. Keep the copyright lines of the code you translate, and add ours, as in `facet/rust/placement/src/lib.rs`.

## Checks, all of them
- Unit tests in the crate, for normal and odd cases.
- A comparison: `tests/facet/NAME.cpp` runs KWin's original code and ours on the same random input and counts differences. `tests/facet/compare.sh` cuts the original functions out of git; add your piece to `pieces` and to its `case`. The original has to come from git, never from a copy you typed. Look at `snapping.cpp`, `stacking.cpp` and `gestures.cpp`. Cover the odd cases on purpose, and make sure the comparison can fail: change something in the Rust code for a moment and see it reported.
- KWin's own tests: `tools/facet.sh build`, then `tools/facet.sh test -R 'names that fit'`. Never change a test of KWin's.
- `tools/cargo.sh clippy --manifest-path facet/rust/Cargo.toml --all-targets -- -D warnings`
- Speed: the comparison prints both. Being up to twice as slow is fine where it takes nanoseconds. It is not fine in something that runs for every frame and every window.

## Faithful
Same results as the original, bit for bit, also where the original is odd. If you find a real mistake in KWin (a crash, a hang, uninitialised memory), fix it in ours, say so at the top of the comparison, and report it. Don't "improve" anything else.

## Style
Like the code that is there: short, plain names, comments that say why. No abbreviations in comments, no em dashes. One struct or function per idea. Fewer lines are better than more.
