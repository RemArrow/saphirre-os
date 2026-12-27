use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    let builder = CxxQtBuilder::new_qml_module(QmlModule::new("Saphirre.FacetWindows").qml_files(["qml/Main.qml"])).qt_module("Quick").qt_module("DBus").file("src/talk.rs");
    // SAFETY: only adds folders with headers.
    let builder = unsafe {
        builder.cc_builder(|cc| {
            for folder in ["KAuth", "KAuthCore", "KCoreAddons", "KGlobalAccel", "KWindowSystem"] {
                cc.include(format!("/usr/include/KF6/{folder}"));
            }
        })
    };
    builder.build();
    println!("cargo::rerun-if-changed=src/kde.h");
    for library in ["KF6AuthCore", "KF6CoreAddons", "KF6GlobalAccel", "KF6WindowSystem"] {
        println!("cargo::rustc-link-lib={library}");
    }
    // Brings the translations of KDE's controls. It has to be there when the program starts.
    println!("cargo::rustc-link-arg-bins=-Wl,--no-as-needed,-lKirigami,--as-needed");
}
