// Everything of Qt's and KDE's that the pages use comes first, because after this nothing in a class is private: the
// comparison looks at whatever it likes. See pages.sh.
#pragma once
#include <QtCore>
#include <QtDBus>
#include <QtGui>
#include <QtQml>
#include <QtQuick>
#include <QtWidgets>

#include <sstream>

#include <KAboutApplicationDialog>
#include <KAboutData>
#include <KActionCollection>
#include <KCMultiDialog>
#include <KColorSchemeManager>
#include <KConfigGroup>
#include <KGlobalAccel>
#include <KKeySequenceWidget>
#include <KLocalizedString>
#include <KPluginFactory>
#include <KQuickConfigModule>
#include <KPackage/PackageLoader>
#include <KSharedConfig>
#include <KWindowSystem>
#include <PlasmaActivities/Consumer>
#include <PlasmaActivities/Info>

#include <KDecoration3/Decoration>
#include <KDecoration3/DecorationSettings>
#include <KDecoration3/DecorationThemeProvider>

#define private public
#define protected public
