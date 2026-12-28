// What somebody does on the page for the window switcher, for switchpage.cpp and both sides of it.
#pragma once
#include <QtCore>

enum class Deed {
    Click, // a box or a button
    Choose, // from a list
    Shortcut,
    Load,
    Save,
    Defaults,
    Indicators, // shows what isn't as at the start
    Layouts, // there are other ones now
    Count,
};
struct Step
{
    Deed deed;
    int form, a, b;
};
using Script = QList<Step>;
