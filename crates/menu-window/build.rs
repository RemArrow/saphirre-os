use cxx_qt_build::{CxxQtBuilder, QmlModule};
use std::fs;

fn main() {
    // Qt keeps the headers for this in a folder with its version.
    let folder = "/usr/include/qt6/QtWaylandClient";
    let version = fs::read_dir(folder).expect("Qt's Wayland headers").flatten().map(|e| e.file_name().to_string_lossy().into_owned()).find(|n| n.starts_with("6."));
    let version = version.expect("Qt's own Wayland headers");
    let builder = CxxQtBuilder::new_qml_module(QmlModule::new("Saphirre.Menus").qml_files(["qml/Main.qml", "qml/Corner.qml", "qml/Entries.qml"])).qt_module("Quick").qt_module("WaylandClient").file("src/talk.rs");
    // SAFETY: only adds folders with headers.
    let builder = unsafe {
        builder.cc_builder(move |cc| {
            for name in ["QtWaylandClient", "QtWaylandGlobal", "QtGui", "QtCore"] {
                cc.include(format!("/usr/include/qt6/{name}/{version}")).include(format!("/usr/include/qt6/{name}/{version}/{name}"));
            }
        })
    };
    builder.build();
    println!("cargo::rerun-if-changed=src/kde.h");
    // Brings the translations of KDE's controls. It has to be there when the program starts.
    println!("cargo::rustc-link-arg-bins=-Wl,--no-as-needed,-lKirigami,--as-needed");
}
