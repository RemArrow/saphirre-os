// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later
// Makes up what displays could send as their EDID: sound ones, sloppy ones, damaged ones and hostile ones.
#pragma once
#include "compare.h"
#include <algorithm>
#include <cstdint>
#include <initializer_list>
#include <vector>

using Bytes = std::vector<uint8_t>;

inline int oneOf(std::initializer_list<int> all) { return *(all.begin() + roll(all.size())); }
inline bool rarely(int sides) { return roll(sides) == 0; }

inline void fixSum(Bytes &all, size_t begin, size_t end)
{
    uint8_t sum = 0;
    for (size_t i = begin; i < end; ++i) {
        sum += all[i];
    }
    all[end] = -sum;
}

inline uint8_t anyByte() { return rarely(4) ? oneOf({0, 1, 2, 4, 127, 128, 254, 255}) : roll(256); }

// One of the four entries at the end of the first block.
inline void fillEntry(uint8_t *entry)
{
    std::generate(entry, entry + 18, anyByte);
    if (rarely(20)) {
        return;
    }
    if (roll(5) < 2) {
        const int width = roll(4096), height = rarely(8) ? 0 : roll(4096);
        int across = roll(4096), down = roll(4096);
        if (!rarely(4) && width && height) {
            // Close to the shape of the picture, on both sides of what still counts.
            across = 1 + roll(1200);
            down = std::clamp(int(across / (double(width) / height + roll(-0.2, 0.2))), 0, 4095);
        } else if (rarely(2)) {
            std::tie(across, down) = std::initializer_list<std::pair<int, int>>{{16, 9}, {4, 3}, {16, 3}, {4, 9}, {0, 9}, {16, 0}}.begin()[roll(6)];
        }
        entry[0] |= rarely(8) ? 0 : 1;
        entry[2] = width, entry[5] = height, entry[12] = across, entry[13] = down;
        entry[4] = (width >> 8) << 4 | roll(16);
        entry[7] = (height >> 8) << 4 | roll(16);
        entry[14] = (across >> 8) << 4 | down >> 8;
        return;
    }
    entry[0] = entry[1] = 0;
    entry[2] = rarely(10) ? anyByte() : 0;
    entry[3] = rarely(6) ? roll(256) : rarely(4) ? oneOf({0x0f, 0x10, 0xf7, 0xf8, 0xf9, 0xfa, 0xfb}) : oneOf({0xfc, 0xfd, 0xfe, 0xff});
    if (entry[3] == 0xfd) {
        entry[4] = roll(3) ? oneOf({0, 0, 2, 3, 8, 10, 12, 15}) : roll(256);
        for (int i : {5, 7}) {
            entry[i] = rarely(12) ? 0 : roll(256);
            entry[i + 1] = rarely(4) ? roll(256) : rarely(8) ? entry[i] : std::min(255, entry[i] + roll(100));
        }
        entry[10] = rarely(5) ? roll(256) : oneOf({0, 1, 2, 3, 4});
    } else if (!rarely(6)) {
        entry[4] = 0;
        for (int i = 5; i < 18; ++i) {
            entry[i] = roll(3) ? 'A' + roll(58) : oneOf({' ', ' ', '\n', '\n', '\t', '\v', '\f', '\r', 0, 0xa0, '7', '\n'});
        }
        if (rarely(5)) {
            entry[5] = oneOf({' ', '\n', 0});
        }
    }
}

// Televisions: blocks with a kind and a length, from 4 on, then timings.
inline void fillNotes(uint8_t *at, int room, bool sloppy)
{
    while (room > 0) {
        int kind = roll(8), length = roll(32);
        if (roll(5) < 3) {
            kind = 7, length = 1 + roll(8);
        }
        if (!sloppy) {
            length = std::min(length, room - 1);
        }
        *at = kind << 5 | (length & 31);
        for (int i = 1; i <= length && i < room; ++i) {
            at[i] = rarely(4) ? 0 : anyByte();
        }
        if (kind == 7 && length > 0 && room > 1) {
            at[1] = rarely(3) ? oneOf({0, 1, 2, 7, 8, 13, 14, 15, 17, 18, 19, 20, 32, 34, 35, 42, 120, 121}) : oneOf({5, 6});
        }
        at += length + 1;
        room -= length + 1;
    }
}

inline void fillTelevision(uint8_t *block)
{
    block[0] = 2;
    block[1] = rarely(4) ? roll(256) : 3;
    block[2] = rarely(10) ? roll(256) : rarely(10) ? 0 : 4 + roll(124);
    if (block[2] > 4 && block[2] < 128 && !rarely(10)) {
        fillNotes(block + 4, block[2] - 4, rarely(8));
    }
}

inline void fillDisplayId(uint8_t *block)
{
    const bool second = rarely(2);
    block[0] = 0x70;
    block[1] = rarely(20) ? roll(256) : (second ? 0x20 : 0x10) | (rarely(3) ? roll(16) : 0);
    int length = rarely(20) ? roll(256) : rarely(4) ? 121 : roll(122);
    block[2] = length;
    block[3] = rarely(20) ? roll(256) : roll(second ? 9 : 7);
    block[4] = 0;
    length = std::min(length, 121);
    int at = 5;
    while (at < 5 + length && !rarely(12)) {
        const int room = 5 + length - at - 3;
        int kind = roll(5) ? (second ? oneOf({0x81, 0x81, 0x20, 0x21, 0x22, 0x2d, 0x7e}) : oneOf({1, 3, 3, 4, 4})) : rarely(3) ? roll(256) : oneOf({0, 2, 5, 6, 0x10, 0x12, 0x13, 0x7e, 0x7f, 0x81});
        int size = roll(30);
        switch (kind) {
        case 1: size = rarely(12) ? size : 12; break;
        case 3: size = (1 + roll(3)) * 20 + (rarely(8) ? roll(20) : 0); break;
        case 4: size = (1 + roll(5)) * 11 + (rarely(8) ? roll(11) : 0); break;
        case 0x12: size = rarely(3) ? size : 22; break;
        }
        if (size > room && !rarely(12)) {
            size = kind == 1 || kind == 0x12 ? -1 : std::max(room, 0);
        }
        if (size < 0) {
            break;
        }
        const int fits = std::clamp(room, 0, size);
        block[at] = kind;
        if (room >= -1) {
            block[at + 1] = rarely(4) ? roll(256) : 0;
        }
        if (room >= 0) {
            block[at + 2] = size;
            std::generate(block + at + 3, block + at + 3 + fits, anyByte);
            if (kind == 0x81) {
                fillNotes(block + at + 3, fits, rarely(6));
            } else if (kind == 1 && fits >= 8 && !rarely(3)) {
                block[at + 8] |= 1, block[at + 10] |= rarely(4) ? 0 : 1;
            }
        }
        at += 3 + size;
    }
    if (at < 5 + length) {
        std::fill(block + at, block + 5 + length, rarely(12) ? roll(256) : 0);
    }
    Bytes sum(block, block + 128);
    if (!rarely(20)) {
        fixSum(sum, 1, 5 + length);
        block[5 + length] = sum[5 + length];
    }
}

inline Bytes makeEdid(const std::vector<Bytes> &real)
{
    Bytes all;
    if (rarely(100)) {
        all.resize(roll(400));
        std::generate(all.begin(), all.end(), anyByte);
        return all;
    }
    if (rarely(6) && !real.empty()) {
        all = real[roll(real.size())];
    } else {
        all.resize(128);
        std::generate(all.begin(), all.end(), anyByte);
        const uint8_t header[] = {0, 255, 255, 255, 255, 255, 255, 0};
        std::copy(header, header + 8, all.begin());
        all[18] = 1;
        all[19] = rarely(12) ? roll(256) : oneOf({0, 1, 2, 3, 3, 4, 4, 4, 4, 5});
        if (rarely(3)) {
            std::fill_n(all.begin() + 12, 4, 0);
        }
        if (!rarely(3)) {
            // The colors of real displays, more or less.
            const uint8_t colors[] = {0xee, 0x91, 0xa3, 0x54, 0x4c, 0x99, 0x26, 0x0f, 0x50, 0x54};
            for (int i = 0; i < 10; ++i) {
                all[25 + i] = rarely(4) ? colors[i] + roll(40) - 20 : colors[i];
            }
        }
        for (int i = 54; i < 126; i += 18) {
            fillEntry(all.data() + i);
        }
        const int more = oneOf({0, 1, 1, 1, 2, 2, 3, 4});
        for (int i = 1; i <= more; ++i) {
            all.resize(128 * (i + 1));
            uint8_t *block = all.data() + 128 * i;
            switch (roll(8)) {
            case 0:
                std::generate(block, block + 128, anyByte);
                block[0] = oneOf({0, 2, 0x10, 0x40, 0x50, 0x60, 0x70, 0xf0, 0xff});
                break;
            case 1: case 2: case 3: fillTelevision(block); break;
            default: fillDisplayId(block); break;
            }
        }
        all[126] = more;
    }
    // Something breaks on the way, before or after the sums were made.
    const auto damage = [&] {
        for (int i = roll(4); i >= 0 && !all.empty(); --i) {
            all[roll(all.size())] = anyByte();
        }
    };
    if (rarely(6)) {
        damage();
    }
    if (rarely(15)) {
        all[126] = anyByte();
    }
    for (size_t i = 0; i + 128 <= all.size(); i += 128) {
        if (!rarely(60)) {
            fixSum(all, i, i + 127);
        }
    }
    if (rarely(30)) {
        damage();
    }
    if (rarely(20)) {
        all.resize(rarely(3) ? all.size() / 128 * 128 + 128 * roll(3) : roll(all.size() + 200));
    }
    return all;
}
