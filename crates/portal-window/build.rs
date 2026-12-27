use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    let files = ["Main", "Answer", "Picture", "Launcher", "PickIcon", "Choices", "Person", "Devices", "Programs", "Screenshot"].map(|name| format!("qml/{name}.qml"));
    let builder = CxxQtBuilder::new_qml_module(QmlModule::new("Saphirre.Portal").qml_files(files)).qt_module("Quick").file("src/talk.rs");
    // SAFETY: only adds folders with headers.
    let builder = unsafe {
        builder.cc_builder(|cc| {
            for name in ["KConfig", "KConfigCore", "KCoreAddons", "KIconThemes", "KIO", "KIOCore", "KIOGui", "KService", "KWidgetsAddons", "KWindowSystem"] {
                cc.include(format!("/usr/include/KF6/{name}"));
            }
        })
    };
    builder.build();
    println!("cargo::rerun-if-changed=src/kde.h");
    for name in ["ConfigCore", "CoreAddons", "IconThemes", "KIOGui", "Service", "WindowSystem"] {
        println!("cargo::rustc-link-lib=KF6{name}");
    }
    // Brings the translations of KDE's controls. It has to be there when the program starts.
    println!("cargo::rustc-link-arg-bins=-Wl,--no-as-needed,-lKirigami,--as-needed");
}
