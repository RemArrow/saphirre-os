use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    let builder = CxxQtBuilder::new_qml_module(QmlModule::new("Saphirre.Login").qml_files(["qml/Main.qml", "qml/Page.qml"])).qt_module("Quick").file("src/talk.rs");
    // SAFETY: only adds folders with headers.
    let builder = unsafe {
        builder.cc_builder(|cc| {
            cc.include("/usr/include/qt6/QtQmlIntegration");
            for folder in ["KConfig", "KConfigCore", "KConfigGui", "KConfigQml", "KCoreAddons", "KI18n", "KI18nQml", "KPackage", "KScreen"] {
                cc.include(format!("/usr/include/KF6/{folder}"));
            }
        })
    };
    builder.build();
    println!("cargo::rerun-if-changed=src/kde.h");
    for library in ["KF6ConfigCore", "KF6ConfigGui", "KF6ConfigQml", "KF6I18nQml", "KF6Package", "KF6ScreenDpms"] {
        println!("cargo::rustc-link-lib={library}");
    }
}
