use cxx_qt_build::CxxQtBuilder;

fn main() {
    let builder = CxxQtBuilder::new().qt_module("Quick").qt_module("Qml").qt_module("DBus").qt_module("Network")
        .qrc("fallback.qrc").file("src/main.rs").cpp_files(["src/types.h", "src/kde.cpp"]);
    // Safety: only adds folders with headers.
    let builder = unsafe {
        builder.cc_builder(|cc| {
            for folder in ["qt6/QtQmlIntegration", "PlasmaQuick", "Plasma", "KF6/KConfig", "KF6/KConfigCore", "KF6/KConfigGui", "KF6/KConfigQml",
                "KF6/KCoreAddons", "KF6/KCrash", "KF6/KI18n", "KF6/KI18nQml", "KF6/KPackage", "KF6/KScreen", "KF6/KIO", "KF6/KIOCore"] {
                cc.include(format!("/usr/include/{folder}"));
            }
        })
    };
    builder.build();
    println!("cargo::rerun-if-changed=src/kde.h");
    for library in ["KF6ConfigCore", "KF6ConfigGui", "KF6ConfigQml", "KF6CoreAddons", "KF6Crash", "KF6I18n", "KF6I18nQml", "KF6Package",
        "KF6ScreenDpms", "KF6KIOCore", "PlasmaQuick", "LayerShellQtInterface"] {
        println!("cargo::rustc-link-lib={library}");
    }
}
