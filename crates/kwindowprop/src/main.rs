// SPDX-FileCopyrightText: 2025 David Redondo <kde@david-redondo.de>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Turns the mouse into a cross and says what the compositor knows about the window that somebody clicks on, in place of
//! KWin's `kwindowprop`.
use std::collections::BTreeMap;
use std::io::Write;
use std::process::ExitCode;
use std::time::Duration;
use zbus::blocking::connection::Builder;
use zbus::zvariant::{OwnedValue, Value};

/// Somebody has pressed Escape.
const NO_WINDOW: &str = "org.kde.KWin.Error.UserCancel";

fn text(value: &Value<'_>) -> String {
    match value {
        Value::Str(v) => v.to_string(),
        Value::Bool(v) => v.to_string(),
        Value::F64(v) => v.to_string(),
        Value::I16(v) => v.to_string(),
        Value::U16(v) => v.to_string(),
        Value::I32(v) => v.to_string(),
        Value::U32(v) => v.to_string(),
        Value::I64(v) => v.to_string(),
        Value::U64(v) => v.to_string(),
        Value::Value(v) => text(v),
        Value::Array(v) => v.iter().map(text).collect::<Vec<_>>().join(", "),
        _ => String::new(),
    }
}

/// People look for the right window, so they have ten minutes.
fn ask() -> zbus::Result<BTreeMap<String, OwnedValue>> {
    let bus = Builder::session()?.method_timeout(Duration::from_mins(10)).build()?;
    bus.call_method(Some("org.kde.KWin"), "/KWin", Some("org.kde.KWin"), "queryWindowInfo", &())?.body().deserialize()
}

fn main() -> ExitCode {
    let error = match ask() {
        Ok(all) => {
            let lines: String = all.iter().map(|(name, value)| format!("{name}: {}\n", text(value))).collect();
            // Maybe nobody wants to read all of it.
            let _ = std::io::stdout().write_all(lines.as_bytes());
            return ExitCode::SUCCESS;
        }
        Err(zbus::Error::MethodError(name, ..)) if name == NO_WINDOW => return ExitCode::SUCCESS,
        Err(zbus::Error::MethodError(name, why, _)) => format!("{name}:{}", why.unwrap_or_default()),
        Err(e) => e.to_string(),
    };
    eprintln!("{error}");
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values() {
        let all = [
            (Value::from("a b"), "a b"), (true.into(), "true"), (7i32.into(), "7"), ((-7i32).into(), "-7"), (10.5f64.into(), "10.5"), (1000f64.into(), "1000"), ((-0.25f64).into(), "-0.25"),
            (vec!["one"].into(), "one"), (vec!["one", "two"].into(), "one, two"), (Vec::<&str>::new().into(), ""), (Value::new((1, 2)), ""),
        ];
        for (value, wanted) in all {
            assert_eq!(text(&value), wanted);
        }
    }
}
