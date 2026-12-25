use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    CxxQtBuilder::new_qml_module(QmlModule::new("Saphirre.Space").qml_files(["qml/Main.qml"])).qt_module("Quick").file("src/settings.rs").build();
    // Brings the translations of KDE's controls. It has to be there when the program starts.
    println!("cargo::rustc-link-arg-bins=-Wl,--no-as-needed,-lKirigami,--as-needed");
}
