// A made-up OpenGL for comparisons. It writes down what it is told, and gives the same answers to both sides as long as they
// ask the same.
#pragma once
#include <epoxy/gl.h> // before Qt's

#include <QtCore>

#include "compare.h"

#include <cstring>
#include <map>
#include <set>
#include <string>

struct Card
{
    std::vector<std::string> log;
    bool writes = true;
    std::mt19937 luck;
    unsigned names = 0;
    std::map<unsigned, std::vector<char>> memory;
    unsigned bound = 0;
    std::set<size_t> fences;
    std::vector<size_t> passed;

    bool lucky(int sides) { return luck() % sides == 0; }
};
inline Card *card = nullptr;

inline std::string asText(const void *value) { return value ? "+" + std::to_string(size_t(value)) : "null"; }
template<typename T> std::string asText(const T &value) requires std::is_arithmetic_v<T> { return std::to_string(value); }
template<typename T> std::string asText(const T &value) requires std::is_enum_v<T> { return std::to_string(int(value)); }
inline std::string asText(const std::string &value) { return value; }
inline std::string contents(const void *data, size_t size)
{
    return !card->writes ? "" : data ? "<" + std::to_string(size) + ":" + std::to_string(std::hash<std::string_view>()(std::string_view(static_cast<const char *>(data), size))) + ">" : "null";
}

template<typename... T> void told(const char *name, const T &...values)
{
    if (card->writes) {
        std::string line = name;
        ((line += ' ', line += asText(values)), ...);
        card->log.push_back(std::move(line));
    }
}

template<typename T> void giveNames(const char *name, int count, T *names)
{
    for (int i = 0; i < count; ++i) {
        names[i] = ++card->names;
        told(name, names[i]);
    }
}
template<typename T> void takeNames(const char *name, int count, const T *names)
{
    for (int i = 0; i < count; ++i) {
        told(name, names[i]);
        card->memory.erase(names[i]);
    }
}

// What was printed belongs to what is compared.
inline void listen()
{
    qInstallMessageHandler([](QtMsgType, const QMessageLogContext &, const QString &text) {
        card ? told("message", text.toStdString()) : void(fprintf(stderr, "%s\n", qPrintable(text)));
    });
}

inline void compareLogs(const char *what, const Card &before, const Card &after)
{
    if (before.log == after.log) {
        return;
    }
    if (++differences <= 10) {
        size_t at = 0;
        while (at < before.log.size() && at < after.log.size() && before.log[at] == after.log[at]) {
            ++at;
        }
        const auto line = [at](const Card &side) { return at < side.log.size() ? side.log[at].substr(0, 300) : std::string("nothing"); };
        printf("%s: call %zu differs\n  original: %s\n  ours:     %s\n", what, at, line(before).c_str(), line(after).c_str());
    }
}
