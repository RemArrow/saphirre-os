/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    Texts of Qt's, as rust/ffi/src/text.rs reads them. Both files must say the same.
*/
#pragma once

#include <QString>

namespace KWin::Facet
{

// Stays valid as long as the text that it was made from.
struct Utf16
{
    Utf16(const QString &text)
        : data(reinterpret_cast<const char16_t *>(text.constData()))
        , len(text.size())
    {
    }
    QString string() const { return QString(reinterpret_cast<const QChar *>(data), len); }
    const char16_t *data;
    size_t len;
};

}
