// What somebody does on the page for window rules, for rulepage.cpp and both sides of it.
#pragma once
#include <QtCore>

enum class Deed {
    Load,
    Save,
    Edit,
    Create,
    Remove,
    Move,
    Duplicate,
    Rename,
    Toggle,
    Point, // at a window, for suggestions
    Configure, // a window, from its menu
    Accept, // a suggestion
    SetValue,
    SetPolicy,
    SetEnabled,
    Export,
    Import,
    Count,
};
struct Step
{
    Deed deed;
    uint a, b, c;
    QString text;
    QVariantMap window;
};
// strange: values that the page has no words for are fine.
using Script = QList<Step>;

inline const QStringList theTexts{"", "mail", "org.kde.mail", "mail org.kde.mail", " spaces ", "il or", "localhost", "box", "Inbox (3)", "^mail$", "m.*l$", "[", "Почта", "Dark", "Meta+F", "unknown", "a,b"};
// Everything that a rule can decide, in the order of Rules::Subject.
inline const QStringList theSubjects{"placement", "minsize", "maxsize", "opacityactive", "opacityinactive", "decocolor", "fsplevel", "fpplevel", "acceptfocus", "closeable", "disableglobalshortcuts",
                                     "layer", "adaptivesync", "tearing", "position", "size", "ignoregeometry", "desktops", "screen", "activity", "maximizevert", "maximizehoriz", "minimize", "skiptaskbar",
                                     "skippager", "skipswitcher", "above", "below", "fullscreen", "decorationpolicy", "shortcut", "desktopfile", "excludefromcapture"};
