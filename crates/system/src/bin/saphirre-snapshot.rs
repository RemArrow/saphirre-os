use anyhow::{Context, Result, bail};
use saphirre_system::{is_installed, require_root, snapshot};
use std::os::unix::process::{CommandExt, parent_id};
use std::process::{Command, Stdio};

const HELP: &str = "\
saphirre-snapshot: save and restore the system

  list                 show snapshots
  create [REASON]      save the system as it is now
  restore ID           go back to a snapshot at the next restart
  delete ID            remove a snapshot

Snapshots cover the system, not your files in /home.";

fn id(arg: Option<&String>) -> Result<u32> {
    arg.context("which snapshot? See: saphirre-snapshot list")?
        .parse()
        .context("the snapshot ID must be a number")
}

/// Nobody should shut down while pacman replaces files. The desktop shows who prevents it, and why. Ends with this program.
fn hold(pid: u32) {
    let blocker = Command::new("systemd-inhibit")
        .args(["--what=shutdown", "--mode=block", "--who=Software", "--why=Packages are being installed or removed."])
        .args(["tail", "-s0.2", "-f", "/dev/null"])
        .arg(format!("--pid={pid}"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
    if let Err(e) = blocker {
        eprintln!("Nothing keeps the computer from shutting down: {e}");
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        // Called by pacman before every transaction.
        Some("pacman-hook") => {
            if snapshot::booted().is_some() {
                bail!("you are running a snapshot, so changes to packages would be lost at the next restart. To keep this snapshot: saphirre-snapshot restore ID");
            }
            if !is_installed() {
                return Ok(());
            }
            hold(parent_id());
            if std::env::var_os(snapshot::DONE_ENV).is_some() {
                return Ok(());
            }
            let s = snapshot::create("before package changes", true)?;
            println!("Saved snapshot {}", s.id);
        }
        Some("list") => {
            require_root()?;
            let all = snapshot::list()?;
            if all.is_empty() {
                println!("No snapshots yet.");
            }
            for s in all {
                println!("{:>4}  {}  {}", s.id, s.created, s.reason);
            }
        }
        Some("create") => {
            require_root()?;
            let reason = if args.len() > 1 { args[1..].join(" ") } else { "made by hand".into() };
            let s = snapshot::create(&reason, false)?;
            println!("Saved snapshot {}", s.id);
        }
        Some("restore") => {
            require_root()?;
            let id = id(args.get(1))?;
            let saved = snapshot::restore(id)?;
            println!("Snapshot {id} will be used after you restart.\nThe system from before is saved as snapshot {}.", saved.id);
        }
        Some("delete") => {
            require_root()?;
            snapshot::delete(id(args.get(1))?)?;
        }
        None | Some("help" | "-h" | "--help") => println!("{HELP}"),
        Some(other) => bail!("unknown command {other}\n\n{HELP}"),
    }
    Ok(())
}
