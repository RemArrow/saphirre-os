#!/usr/bin/python3 -I
# SPDX-FileCopyrightText: 2026 The Saphirre OS authors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Writes crates/search/src/letters.rs: what Qt knows about letters, as far as the search needs it.

Usage: tools/letters.py QUNICODETABLES > crates/search/src/letters.rs
The file is src/corelib/text/qunicodetables.cpp of the Qt that we ship. `same_words` in the comparison finds out when it
is time to do this again.
"""
import re
import sys

text = open(sys.argv[1]).read()


def table(name):
    start = text.index("{", text.index(name + "[] = {"))
    return re.sub(r"//.*", "", text[start + 1:text.index("};", start)])


trie = [int(n, 0) for n in re.findall(r"0x[0-9a-f]+|\d+", table("uc_property_trie"))]
kinds = [[int(n) for n in re.findall(r"-?\d+", row)] for row in re.findall(r"\{([^}]*)\}", table("uc_properties"))]


def kind(c):
    at = trie[c >> 5] + (c & 0x1F) if c < 0x11000 else trie[((c - 0x11000) >> 8) + 0x880] + (c & 0xFF)
    return kinds[trie[at]]


thai = kind(0xE01)[16]


def bits(c):
    row = kind(c)
    category, picture, word, script = row[0], row[11] == 14, row[12], row[16]
    mark = category <= 2
    # Punctuation, spaces, and what can't be printed. Halves of a letter are neither.
    skip = 6 <= category <= 10 or 12 <= category <= 13 or 19 <= category <= 25
    # Marks, symbols, and what can't be printed. Texts don't have many of them.
    odd = mark or 9 <= category <= 13 or 26 <= category <= 29
    return word | picture << 5 | (1 if skip else 2 if mark else 0) << 6 | (0 if script <= 2 else 1 if script == thai else 2) << 8 | odd << 10


rows, last = [], None
for c in range(0x110000):
    now = bits(c)
    if now != last:
        rows.append(f"0x{c << 11 | now:x}")
        last = now

version = re.search(r"Unicode_(\d+)_(\d+)", open(sys.argv[1].replace("tables.cpp", "tables_p.h")).read())
print(f"""// SPDX-FileCopyrightText: 1991-2025 Unicode, Inc.
// SPDX-FileCopyrightText: The Qt Company Ltd.
// SPDX-License-Identifier: Unicode-3.0

//! Made by tools/letters.py from Qt's tables for Unicode {version[1]}.{version[2]}. Each number is the first letter of a row, and what all in
//! that row are: `words.rs` takes it apart.
#[rustfmt::skip]
pub const LETTERS: [u32; {len(rows)}] = [""")
line = "   "
for row in rows:
    if len(line) + len(row) > 150:
        print(line)
        line = "   "
    line += f" {row},"
print(line)
print("];")
