use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    CxxQtBuilder::new_qml_module(QmlModule::new("Saphirre.Installer").qml_files([
        "qml/Main.qml",
        "qml/Page.qml",
        "qml/WelcomePage.qml",
        "qml/DiskPage.qml",
        "qml/AccountPage.qml",
        "qml/BundlesPage.qml",
        "qml/InstallPage.qml",
    ]))
    .qt_module("Quick")
    .file("src/engine.rs")
    .build();
}
