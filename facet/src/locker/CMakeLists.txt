# SPDX-FileCopyrightText: 2026 The Saphirre OS authors
# SPDX-License-Identifier: GPL-3.0-or-later

set(locker_sources locker.cpp interface.cpp globalaccel.cpp powermanagement_inhibition.cpp emergencywindow.cpp logind.cpp)
ecm_qt_declare_logging_category(locker_sources HEADER kscreenlocker_logging.h IDENTIFIER KSCREENLOCKER CATEGORY_NAME kscreenlocker)
qt_add_dbus_adaptor(locker_sources ${KSCREENLOCKER_DBUS_INTERFACES_DIR}/kf6_org.freedesktop.ScreenSaver.xml interface.h ScreenLocker::Interface screensaveradaptor ScreenSaverAdaptor)
qt_add_dbus_adaptor(locker_sources ${KSCREENLOCKER_DBUS_INTERFACES_DIR}/org.kde.screensaver.xml interface.h ScreenLocker::Interface kscreensaveradaptor KScreenSaverAdaptor)
qt_add_dbus_interface(locker_sources kf6_org.kde.Solid.PowerManagement.PolicyAgent.xml powerdevilpolicyagent)

add_library(facet_locker STATIC ${locker_sources})
set_target_properties(facet_locker PROPERTIES POSITION_INDEPENDENT_CODE ON)
target_compile_definitions(facet_locker PRIVATE TRANSLATION_DOMAIN="kscreenlocker" kwin_EXPORTS)
configure_file(${KDE_INSTALL_FULL_KCFGDIR}/kscreenlockersettings.kcfg kscreenlockersettings.kcfg COPYONLY)
kconfig_add_kcfg_files(facet_locker GENERATE_MOC kscreensaversettingsbase.kcfgc)
target_link_libraries(facet_locker PRIVATE facet Qt::Widgets Qt::DBus KF6::IdleTime KF6::GlobalAccel KF6::Notifications KF6::WindowSystem KF6::ConfigGui KF6::I18n)
target_link_libraries(kwin PRIVATE facet_locker)
