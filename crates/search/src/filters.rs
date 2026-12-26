// SPDX-FileCopyrightText: 2010-2014 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2010-2011 Sebastian Trueg <trueg@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What nobody searches for: files that programs make for themselves. This is KDE's list, and the number that says how new
//! it is. People can change it.
pub const VERSION: i32 = 9;

pub const FILTERS: &[&str] = &[
    "*~", "*.part", "*.o", "*.la", "*.lo", "*.loT", "*.moc", "moc_*.cpp", "qrc_*.cpp", "ui_*.h", "cmake_install.cmake", "CMakeCache.txt",
    "CTestTestfile.cmake", "libtool", "config.status", "confdefs.h", "autom4te", "conftest", "confstat", "Makefile.am", "*.gcode", ".ninja_deps",
    ".ninja_log", "build.ninja", "*.csproj", "*.m4", "*.rej", "*.gmo", "*.pc", "*.omf", "*.aux", "*.tmp", "*.po", "*.vm*", "*.nvram", "*.rcore",
    "*.swp", "*.swap", "lzo", "litmain.sh", "*.orig", ".histfile.*", ".xsession-errors*", "*.map", "*.so", "*.a", "*.db", "*.qrc", "*.ini", "*.init",
    "*.img", "*.vdi", "*.vbox*", "vbox.log", "*.qcow2", "*.vmdk", "*.vhd", "*.vhdx", "*.sql", "*.sql.gz", "*.ytdl", "*.tfstate*", "*.class", "*.pyc",
    "*.pyo", "*.elc", "*.qmlc", "*.jsc", "*.fastq", "*.fq", "*.gb", "*.fasta", "*.fna", "*.gbff", "*.faa", "*.fna", "po", "CVS", ".svn", ".git",
    "_darcs", ".bzr", ".hg", "CMakeFiles", "CMakeTmp", "CMakeTmpQmake", ".moc", ".obj", ".pch", ".uic", ".npm", ".yarn", ".yarn-cache", "__pycache__",
    "node_modules", "node_packages", "nbproject", ".terraform", ".venv", "venv", "core-dumps", "lost+found", ".snapshots",
];
