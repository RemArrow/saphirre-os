# SPDX-FileCopyrightText: 2026 Kai Uwe Broulik <kde@broulik.de>
# SPDX-License-Identifier: BSD-3-Clause

# The program itself is crates/facet-windows. This gives its window a name.
configure_file(org.kde.kwin.dialoghelper.desktop.in ${CMAKE_CURRENT_BINARY_DIR}/org.kde.kwin.dialoghelper.desktop @ONLY)
install(FILES ${CMAKE_CURRENT_BINARY_DIR}/org.kde.kwin.dialoghelper.desktop DESTINATION ${KDE_INSTALL_APPDIR})
