// What somebody does on the page for the frames of windows, for framepage.cpp and both sides of it.
#pragma once
#include <QtCore>

enum class Deed {
    Load,
    Save,
    Defaults,
    Theme,
    Width,
    Add,
    Remove,
    Move,
    Up,
    Down,
    Clear,
    Settings, // something that the page only passes on
    Count,
};
struct Step
{
    Deed deed;
    int side, a, b;
};
using Script = QList<Step>;
