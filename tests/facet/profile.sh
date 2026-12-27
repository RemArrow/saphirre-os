# SPDX-FileCopyrightText: 2026 The Saphirre OS authors
# SPDX-License-Identifier: GPL-3.0-or-later
# Sourced by compare.sh. The whole file with the real library for profiles. The original gets another name and works with our
# colours, because those have a comparison of their own.
mkdir -p "$out"/{before,utils}
printf '#pragma once\n#include <QDebug>\n#include <QLoggingCategory>\n#include <QVector3D>\nQ_DECLARE_LOGGING_CATEGORY(KWIN_CORE)\n' > "$out/utils/common.h"
printf '#pragma once\n#include <QString>\ntemplate<typename... T> QString i18n(const char *text, const T &...with) { return (QString::fromUtf8(text) + ... + QString(with)); }\n' > "$out/KLocalizedString"
git -C "$ROOT" archive "$original:facet/src/core" iccprofile.{cpp,h} | tar -x -C "$out/before"
sed -i 's/IccProfile/OldIccProfile/g' "$out"/before/iccprofile.{cpp,h}
# Reading past the end of a tag is an exception instead of a crash.
sed -i -e 's/^    \/\/ ICC profile data is big-endian$/    inside(data, index, sizeof(T));/' \
  -e 's/^static cmsTagSignature stringToSignature/static void inside(std::span<const uint8_t> data, size_t at, size_t len)\n{\n    if (at + len > data.size()) {\n        throw std::out_of_range("a tag");\n    }\n}\n\n&/' \
  -e 's/^        return std::make_tuple(data\[clutOffset + 0\]/        inside(data, clutOffset, 3);\n&/' \
  -e 's/^            const auto mat = parseMatrix(/            inside(data, matrixOffset, matrixSize * 4);\n&/' \
  -e 's/^        const auto mat = parseMatrix(/        inside(data, 8, 36);\n&/' "$out/before/iccprofile.cpp"
[[ $(grep -c 'inside(' "$out/before/iccprofile.cpp") == 5 ]] || die "the original is not what it was"
new="core/colorspace.cpp core/colorpipeline.cpp core/colorpipelinestage.cpp core/colortransformation.cpp core/colorlut3d.cpp core/iccprofile.cpp" here=before/iccprofile.cpp
inside='flags+=" $(pkg-config --cflags lcms2)" libs="$(pkg-config --libs lcms2)"'
