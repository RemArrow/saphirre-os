use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    let builder = CxxQtBuilder::new_qml_module(QmlModule::new("Saphirre.Polkit").qml_files([
        "qml/Main.qml",
        "qml/RejectPasswordAnimation.qml",
        "qml/RejectPasswordPathAnimation.qml",
        "qml/SwitchButton.qml",
    ]))
    .qt_module("Quick")
    .file("src/talk.rs");
    // SAFETY: only adds folders with headers.
    let builder = unsafe {
        builder.cc_builder(|cc| {
            for name in ["KNotifications", "KWindowSystem"] {
                cc.include(format!("/usr/include/KF6/{name}"));
            }
        })
    };
    builder.build();
    println!("cargo::rerun-if-changed=src/kde.h");
    println!("cargo::rustc-link-lib=KF6Notifications");
    println!("cargo::rustc-link-lib=KF6WindowSystem");
    // Nothing here calls it, but it brings the translations of KDE's controls, and has to be there when the program starts.
    // Loaded with the window, it would come too late for the texts in it.
    println!("cargo::rustc-link-arg-bins=-Wl,--no-as-needed,-lKirigami,--as-needed");
}
