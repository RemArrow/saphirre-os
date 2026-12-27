// What the code under comparison did, in order, for the comparisons with a made-up world around whole files.
#pragma once
#include <QString>

#include <array>
#include <bit>
#include <cmath>
#include <string_view>
#include <vector>

struct Deed
{
    std::string_view what;
    std::array<quint64, 14> numbers{};
    QString text;
    bool operator==(const Deed &) const = default;
};
inline std::vector<Deed> deeds;
inline bool quiet = false; // to measure the time
inline quint64 number(double value)
{
    return std::bit_cast<quint64>(std::isnan(value) ? NAN : value);
}
template<typename... T> void did(std::string_view what, T... values)
{
    if (!quiet) {
        quint64 *to = deeds.emplace_back(what).numbers.data();
        ((*to++ = number(values)), ...);
    }
}
inline void did(std::string_view what, const QString &text)
{
    if (!quiet) {
        deeds.emplace_back(what).text = text;
    }
}
inline QString said(const std::vector<Deed> &deeds, size_t i)
{
    if (i >= deeds.size()) {
        return QStringLiteral("nothing");
    }
    QString text = QString::fromLatin1(deeds[i].what.data(), deeds[i].what.size());
    for (quint64 value : deeds[i].numbers) {
        text += u' ' + QString::number(std::bit_cast<double>(value), 'g', 10);
    }
    return text + u' ' + deeds[i].text;
}
