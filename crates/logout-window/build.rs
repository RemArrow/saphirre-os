use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    let builder = CxxQtBuilder::new_qml_module(QmlModule::new("Saphirre.Logout").qml_files(["qml/Main.qml"])).qt_module("Quick").file("src/talk.rs");
    // SAFETY: only adds folders with headers.
    let builder = unsafe {
        builder.cc_builder(|cc| {
            for folder in ["KF6/KI18nQml", "KF6/KI18n", "KF6/KWindowSystem", "qt6/QtQmlIntegration"] {
                cc.include(format!("/usr/include/{folder}"));
            }
        })
    };
    builder.build();
    println!("cargo::rerun-if-changed=src/kde.h");
    println!("cargo::rustc-link-lib=KF6I18nQml");
    println!("cargo::rustc-link-lib=KF6WindowSystem");
}
