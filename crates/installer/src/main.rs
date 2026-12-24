use anyhow::{Context, Result, bail};
use saphirre_installer::{config::Config, install, probe};

fn main() {
    let cmd = std::env::args().nth(1).unwrap_or_default();
    let result = match cmd.as_str() {
        "probe" => probe::probe().and_then(|p| {
            println!("{}", serde_json::to_string(&p)?);
            Ok(())
        }),
        "run" => run(),
        _ => {
            eprintln!("usage: saphirre-install probe | run < config.json");
            std::process::exit(2);
        }
    };
    if let Err(e) = result {
        if cmd == "run" {
            install::emit(install::Event::Error { text: &format!("{e:#}") });
        } else {
            eprintln!("{e:#}");
        }
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    if saphirre_system::require_root().is_err() {
        bail!("The installer needs administrator rights.");
    }
    let c: Config = serde_json::from_reader(std::io::stdin()).context("reading the install settings")?;
    install::install(&c)?;
    install::emit(install::Event::Done);
    Ok(())
}
