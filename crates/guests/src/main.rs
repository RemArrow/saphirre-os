// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Runs modules that other packages have made for KDE's kded6: they are written for Qt. saphirre-modules starts this, only
//! if there are any, and gives them everything that comes in for them. If one of them crashes, ours go on.
#[cxx::bridge]
mod kde {
    unsafe extern "C++" {
        include!("saphirre-guests/src/guests.h");
        fn run() -> i32;
    }
}

fn main() { std::process::exit(kde::run()) }
