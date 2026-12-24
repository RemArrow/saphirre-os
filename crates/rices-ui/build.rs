use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    CxxQtBuilder::new_qml_module(QmlModule::new("Saphirre.Rices").qml_files([
        "qml/Main.qml",
        "qml/GemButton.qml",
        "qml/GemField.qml",
        "qml/Choice.qml",
        "qml/Miniature.qml",
        "qml/RiceCard.qml",
        "qml/MakePage.qml",
    ]))
    .qt_module("Quick")
    .file("src/engine.rs")
    .build();
}
