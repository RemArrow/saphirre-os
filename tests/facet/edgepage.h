// What somebody does on the pages for the edges of the screen, for edgepage.cpp, touchpage.cpp and both sides of them.
#pragma once
#include <QtCore>

enum class Deed {
    Load,
    Save,
    Defaults,
    Choose, // in the menu of an edge
    Settings, // the other things on the page for the mouse
    Highlight,
    Count,
};
struct Step
{
    Deed deed;
    int a, b;
};
using Script = QList<Step>;
