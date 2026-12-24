mod engine;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};
use cxx_qt_lib_extras::QApplication;

fn main() {
    // Not QGuiApplication: KDE's own file dialog is made of widgets.
    let mut app = QApplication::new();
    if let Some(mut app) = app.as_mut() {
        app.as_mut().set_application_name(&QString::from("Rices"));
        QGuiApplication::set_desktop_file_name(&QString::from("org.saphirre.rices"));
    }
    let mut qml = QQmlApplicationEngine::new();
    if let Some(mut qml) = qml.as_mut() {
        // Without this the program would keep running with no window.
        qml.as_mut()
            .on_object_creation_failed(|_, _| {
                eprintln!("the rices window could not be opened");
                std::process::exit(1);
            })
            .release();
        qml.load(&QUrl::from("qrc:/qt/qml/Saphirre/Rices/qml/Main.qml"));
    }
    if let Some(app) = app.as_mut() {
        app.exec();
    }
}
