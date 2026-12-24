//! Bridge between the window and the rice library. Work that takes time happens off the main thread.
use anyhow::{Context, Result, bail};
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QUrl};
use saphirre_rice::apply::{self, Options, Places};
use saphirre_rice::design::{self, Design};
use saphirre_rice::{listing, share};
use serde_json::Value;
use std::path::PathBuf;
use std::pin::Pin;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qurl.h");
        type QUrl = cxx_qt_lib::QUrl;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, rices)]
        #[qproperty(bool, busy)]
        type Engine = super::EngineRust;

        #[qinvokable]
        fn load(self: Pin<&mut Self>);
        /// apply, back, install, replace, remove, export or make, with what it needs as JSON.
        #[qinvokable]
        fn run(self: Pin<&mut Self>, action: &QString, details: &QString);
        /// `problem` is empty when it worked; `result` is the id of the rice.
        #[qsignal]
        fn finished(self: Pin<&mut Self>, action: QString, result: QString, problem: QString);
        /// The colours a rice would get, for the preview.
        #[qinvokable]
        fn palette(&self, accent: &QString, light: bool) -> QString;
        #[qinvokable]
        fn path_of(&self, url: &QUrl) -> QString;
    }

    impl cxx_qt::Threading for Engine {}
}

#[derive(Default)]
pub struct EngineRust {
    rices: QString,
    busy: bool,
}

fn act(action: &str, details: &str) -> Result<String> {
    let p = Places::new()?;
    let d: Value = if details.is_empty() { Value::Null } else { serde_json::from_str(details)? };
    let text = |key: &str| d[key].as_str().with_context(|| format!("no {key} given"));
    let options = Options { allow_code: d["allowCode"] == true, keep_panels: d["keepPanels"] == true };
    Ok(match action {
        "apply" => {
            apply::apply(&p, &apply::find(&p, text("id")?)?, &options)?;
            text("id")?.into()
        }
        "back" => {
            apply::back(&p)?;
            String::new()
        }
        "install" | "replace" => share::install(&p, &PathBuf::from(text("path")?), action == "replace")?.id,
        "remove" => {
            apply::remove(&p, text("id")?)?;
            String::new()
        }
        "export" => {
            let to = PathBuf::from(text("path")?);
            // The file dialog already asked about overwriting.
            let _ = std::fs::remove_file(&to);
            share::export(&apply::find(&p, text("id")?)?, &to)?;
            text("id")?.into()
        }
        "make" => {
            let rice = design::save(&p, &serde_json::from_value::<Design>(d.clone())?)?;
            apply::apply(&p, &rice, &options)?;
            rice.id
        }
        other => bail!("unknown action {other}"),
    })
}

impl qobject::Engine {
    fn load(self: Pin<&mut Self>) {
        let ui = self.qt_thread();
        std::thread::spawn(move || {
            let list = Places::new().map(|p| listing::json(&p)).unwrap_or_else(|_| "[]".into());
            let _ = ui.queue(move |e| e.set_rices(QString::from(list)));
        });
    }

    fn run(mut self: Pin<&mut Self>, action: &QString, details: &QString) {
        if self.rust().busy {
            return;
        }
        self.as_mut().set_busy(true);
        let (action, details) = (action.to_string(), details.to_string());
        let ui = self.qt_thread();
        std::thread::spawn(move || {
            let result = act(&action, &details);
            let list = Places::new().map(|p| listing::json(&p)).unwrap_or_else(|_| "[]".into());
            let _ = ui.queue(move |mut e| {
                e.as_mut().set_busy(false);
                e.as_mut().set_rices(QString::from(list));
                let (id, problem) = match result { Ok(id) => (id, String::new()), Err(err) => (String::new(), format!("{err:#}")) };
                e.finished(QString::from(action), QString::from(id), QString::from(problem));
            });
        });
    }

    fn palette(&self, accent: &QString, light: bool) -> QString {
        use saphirre_rice::{color::Color, model::Mode};
        let accent = Color::try_from(accent.to_string()).unwrap_or(Color([0x20, 0x61, 0xe8]));
        QString::from(listing::colors(&design::palette(accent, if light { Mode::Light } else { Mode::Dark })).to_string())
    }

    fn path_of(&self, url: &QUrl) -> QString {
        url.to_local_file().unwrap_or_default()
    }
}
