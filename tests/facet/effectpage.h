// What somebody does on the pages for effects, for effectpage.cpp and both sides of it.
#pragma once
#include <QtCore>

enum class Deed {
    Set,
    Default, // one effect
    Defaults,
    Save,
    Load,
    Again, // reads everything again, but keeps what is new
    Files, // somebody installs or removes effects
    Settings, // somebody else writes the settings
    About,
    // On the page for virtual desktops, which shows a few of the effects
    Animation,
    NoAnimation,
    AnimationDefaults,
    AnimationSave,
    AnimationLoad,
    Count,
};
struct Step
{
    Deed deed;
    int a, b;
    QByteArray text; // for Settings
    int bus; // see effectpage-bus.h
};
using Script = QList<Step>;

void install(int round); // the files of some effects
