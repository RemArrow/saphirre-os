//! Bridge between the screens and the `saphirre-install` command, which does
//! the work with administrator rights in its own process.
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use saphirre_installer::config::{self, Config};
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::pin::Pin;
use std::process::{Command, Stdio};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, probe)]
        #[qproperty(QString, probe_error)]
        /// "idle", "running", "done" or "failed"
        #[qproperty(QString, state)]
        #[qproperty(QString, step_title)]
        #[qproperty(i32, step_index)]
        #[qproperty(i32, step_total)]
        /// 0 to 1, or -1 when the step has no measurable progress
        #[qproperty(f64, progress)]
        #[qproperty(QString, message)]
        #[qproperty(QString, warnings)]
        type Engine = super::EngineRust;

        #[qinvokable]
        fn load(self: Pin<&mut Self>);
        #[qinvokable]
        fn start(self: Pin<&mut Self>, config: &QString);
        /// Each returns a problem to show, or nothing.
        #[qinvokable]
        fn username_problem(&self, name: &QString) -> QString;
        #[qinvokable]
        fn hostname_problem(&self, name: &QString) -> QString;
        #[qinvokable]
        fn config_problem(&self, config: &QString) -> QString;
        #[qinvokable]
        fn restart(&self);
    }

    impl cxx_qt::Threading for Engine {}
}

#[derive(Default)]
pub struct EngineRust {
    probe: QString,
    probe_error: QString,
    state: QString,
    step_title: QString,
    step_index: i32,
    step_total: i32,
    progress: f64,
    message: QString,
    warnings: QString,
}

fn problem<T, E: std::fmt::Display>(r: Result<T, E>) -> QString {
    QString::from(r.err().map(|e| e.to_string()).unwrap_or_default())
}

fn engine_command(action: &str) -> Command {
    // The test harness points this at a stand-in, so screens can be checked
    // without a disk.
    match std::env::var("SAPHIRRE_ENGINE") {
        Ok(path) => {
            let mut c = Command::new(path);
            c.arg(action);
            c
        }
        Err(_) => {
            // Closing the lid must not put the computer to sleep halfway through.
            let mut c = Command::new("sudo");
            c.args(["-n", "systemd-inhibit", "--what=sleep:handle-lid-switch", "--who=Saphirre OS", "--why=Installing"]);
            c.args(["saphirre-install", action]);
            c
        }
    }
}

impl qobject::Engine {
    fn load(self: Pin<&mut Self>) {
        let ui = self.qt_thread();
        std::thread::spawn(move || {
            let out = engine_command("probe").output();
            let _ = ui.queue(move |mut e| match out {
                Ok(o) if o.status.success() => {
                    e.as_mut().set_probe_error(QString::default());
                    e.set_probe(QString::from(String::from_utf8_lossy(&o.stdout).as_ref()));
                }
                Ok(o) => e.set_probe_error(QString::from(String::from_utf8_lossy(&o.stderr).trim())),
                Err(err) => e.set_probe_error(QString::from(err.to_string())),
            });
        });
    }

    fn username_problem(&self, name: &QString) -> QString {
        problem(config::check_username(&name.to_string()))
    }

    fn hostname_problem(&self, name: &QString) -> QString {
        problem(config::check_hostname(&name.to_string()))
    }

    fn config_problem(&self, config: &QString) -> QString {
        let parsed = serde_json::from_str::<Config>(&config.to_string());
        problem(parsed.map_err(|e| e.to_string()).and_then(|c| c.check().map_err(|e| e.to_string())))
    }

    fn start(mut self: Pin<&mut Self>, config: &QString) {
        if self.rust().state == QString::from("running") {
            return;
        }
        let config = config.to_string();
        self.as_mut().set_state(QString::from("running"));
        self.as_mut().set_message(QString::default());
        self.as_mut().set_warnings(QString::default());
        self.as_mut().set_progress(-1.0);
        let ui = self.qt_thread();
        std::thread::spawn(move || {
            let result = run(&config, |event| {
                let _ = ui.queue(move |e| apply(e, &event));
            });
            let _ = ui.queue(move |mut e| {
                if let Err(text) = result {
                    e.as_mut().set_message(QString::from(text));
                    e.set_state(QString::from("failed"));
                } else {
                    e.set_state(QString::from("done"));
                }
            });
        });
    }

    fn restart(&self) {
        let _ = Command::new("systemctl").arg("reboot").spawn();
    }
}

fn apply(mut e: Pin<&mut qobject::Engine>, event: &Value) {
    let text = |k: &str| QString::from(event[k].as_str().unwrap_or_default());
    match event["type"].as_str() {
        Some("step") => {
            e.as_mut().set_step_title(text("title"));
            e.as_mut().set_step_index(event["index"].as_i64().unwrap_or(0) as i32);
            e.as_mut().set_step_total(event["total"].as_i64().unwrap_or(0) as i32);
            e.set_progress(-1.0);
        }
        Some("progress") => e.set_progress(event["value"].as_f64().unwrap_or(-1.0)),
        Some("warning") => {
            let mut all = e.warnings().to_string();
            if !all.is_empty() {
                all.push_str("\n\n");
            }
            all.push_str(event["text"].as_str().unwrap_or_default());
            e.set_warnings(QString::from(all));
        }
        _ => {}
    }
}

/// Run the install, passing events along. The result is the error to show.
fn run(config: &str, on_event: impl Fn(Value)) -> Result<(), String> {
    let mut child = engine_command("run")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("The installer could not start: {e}"))?;
    // Closing stdin tells the engine that the settings are complete.
    child
        .stdin
        .take()
        .unwrap()
        .write_all(config.as_bytes())
        .map_err(|e| format!("The installer stopped early: {e}"))?;
    let mut stderr = child.stderr.take().unwrap();
    let errors = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        eprint!("{s}"); // into the system log, for when someone needs help
        s
    });
    let (mut done, mut error) = (false, None);
    for line in BufReader::new(child.stdout.take().unwrap()).lines().map_while(Result::ok) {
        let Ok(event) = serde_json::from_str::<Value>(&line) else { continue };
        match event["type"].as_str() {
            Some("done") => done = true,
            Some("error") => error = event["text"].as_str().map(str::to_string),
            _ => on_event(event),
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if done && status.success() {
        return Ok(());
    }
    Err(error.unwrap_or_else(|| format!("The installer stopped unexpectedly. {}", errors.join().unwrap_or_default().trim())))
}
