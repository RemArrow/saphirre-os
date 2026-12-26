use cxx_qt_build::CxxQtBuilder;

fn main() {
    let builder = CxxQtBuilder::new().qt_module("Widgets").qt_module("DBus").file("src/main.rs");
    // SAFETY: only adds a file, and folders with headers.
    let builder = unsafe {
        builder.cc_builder(|cc| {
            cc.file("src/guests.cpp");
            for name in ["KCoreAddons", "KConfig", "KConfigCore", "KDBusAddons"] {
                cc.include(format!("/usr/include/KF6/{name}"));
            }
        })
    };
    builder.build();
    for file in ["guests.cpp", "guests.h"] {
        println!("cargo::rerun-if-changed=src/{file}");
    }
    for name in ["CoreAddons", "ConfigCore", "DBusAddons"] {
        println!("cargo::rustc-link-lib=KF6{name}");
    }
}
