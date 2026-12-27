use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    let builder = CxxQtBuilder::new_qml_module(QmlModule::new("Saphirre.Runner").qml_files(["qml/Main.qml", "qml/RunCommand.qml"])).qt_module("Quick").file("src/talk.rs");
    // SAFETY: only adds folders with headers.
    let builder = unsafe {
        builder.cc_builder(|cc| {
            for folder in ["KF6/KI18n", "KF6/KI18nQml", "KF6/KRunner", "KF6/KConfig", "KF6/KConfigCore", "KF6/KCoreAddons", "KF6/KWindowSystem", "KF6/KPackage", "KF6/KService", "Plasma", "Plasma/plasma", "PlasmaQuick", "qt6/QtQmlIntegration"] {
                cc.include(format!("/usr/include/{folder}"));
            }
        })
    };
    builder.build();
    println!("cargo::rerun-if-changed=src/kde.h");
    for library in ["KF6CoreAddons", "KF6I18n", "KF6I18nQml", "KF6Runner", "KF6WindowSystem", "PlasmaQuick"] {
        println!("cargo::rustc-link-lib={library}");
    }
}
