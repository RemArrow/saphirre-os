// What happens to the page for virtual desktops, for desktopspage.cpp and both sides of it.
#pragma once
#include <QtCore>

enum class Deed {
    SetRows,
    Create,
    Remove,
    Rename,
    Sync,
    Load,
    Defaults,
    Serve, // the window manager answers the oldest call, or something goes wrong
    Other, // another program changes the desktops
    Back, // the window manager is there again
    Gone,
    Count,
};
struct Step
{
    Deed deed;
    uint a, b;
    QString text;
};
using Script = QList<Step>;
