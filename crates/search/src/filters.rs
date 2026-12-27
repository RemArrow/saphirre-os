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

/// Nobody looks into these kinds of files. Their names are still in the index. One of them is on KDE's list twice.
pub const KINDS: &[&str] = &[
    "text/css", "text/x-c++src", "text/x-c++hdr", "text/x-csrc", "text/x-chdr", "text/x-python", "text/x-assembly", "text/x-java", "text/x-objsrc",
    "text/x-ruby", "text/x-scheme", "text/x-pascal", "text/x-fortran", "text/x-erlang", "text/x-cmake", "text/x-lua", "text/x-yacc", "text/x-sed",
    "text/x-haskell", "text/x-copying", "text/x-readme", "text/x-qml", "text/asp", "text/jsx", "text/csx", "text/rust", "text/vnd.trolltech.linguist",
    "application/x-awk", "application/x-cgi", "application/x-csh", "application/x-ipynb+json", "application/x-java", "application/x-javascript",
    "application/x-perl", "application/x-php", "application/x-python", "application/x-sh", "application/xml", "application/javascript",
    "application/json", "application/geo+json", "application/json-patch+json", "application/ld+json", "application/x-ipynb+json",
    "application/pgp-encrypted", "model/obj",
];
