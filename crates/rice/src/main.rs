use anyhow::{Context, Result, bail, ensure};
use saphirre_rice::apply::{self, Options, Places};
use saphirre_rice::model::Rice;
use saphirre_rice::{build, share, theme};
use serde_json::json;
use std::path::Path;

const HELP: &str = "\
saphirre-rice: change the whole look of the desktop

  list [--json]       the rices you have; * is the one in use
  apply NAME          switch to a rice
      --keep-panels   leave your panels as they are
      --allow-code    needed for full rices, which contain programs
  next | prev         switch to the next or previous rice
  back                return to the look before the last switch
  install FILE        add a .rice file or a folder; --replace overwrites
  export NAME [FILE]  save a rice as one file, to share it
  remove NAME         delete one of your rices
  check FOLDER        find mistakes and text that is hard to read
  new NAME            make your own rice, starting from the one in use";

fn main() {
    if let Err(e) = run() {
        eprintln!("saphirre-rice: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |f: &str| args.iter().any(|a| a == f);
    let words: Vec<&str> = args.iter().map(String::as_str).filter(|a| !a.starts_with("--")).collect();
    let options = Options { allow_code: flag("--allow-code"), keep_panels: flag("--keep-panels") };
    let word = |n: usize, what: &str| words.get(n).copied().with_context(|| format!("which {what}?"));
    match words.first().copied().unwrap_or("help") {
        "list" => {
            let p = Places::new()?;
            let now = apply::current().map(|(id, _)| id);
            let rices = apply::all(&p);
            if flag("--json") {
                let list: Vec<_> = rices.iter().filter_map(|(id, r)| r.as_ref().ok().map(|r| {
                    let (m, c) = (&r.m, &r.m.colors);
                    let colors = [c.base, c.surface, c.raised, c.line, c.text, c.accent, c.focus].map(|c| c.to_string());
                    json!({ "id": id, "name": m.name, "author": m.author, "description": m.description, "current": now.as_ref() == Some(id),
                        "code": r.code(), "own": !r.dir.starts_with(apply::SYSTEM), "corner": format!("{:?}", m.shape.corner).to_lowercase(), "size": m.shape.size,
                        "wallpaper": wallpaper_file(&p, r),
                        "colors": colors })
                })).collect();
                println!("{}", serde_json::to_string(&list)?);
                return Ok(());
            }
            for (id, r) in &rices {
                match r {
                    Ok(r) => println!("{} {id:<18} {}", if now.as_ref() == Some(id) { "*" } else { " " }, r.m.description),
                    Err(e) => println!("! {id:<18} {e:#}"),
                }
            }
        }
        "apply" => {
            let p = Places::new()?;
            apply::apply(&p, &apply::find(&p, word(1, "rice")?)?, &options)?;
        }
        step @ ("next" | "prev") => {
            let p = Places::new()?;
            // Rices with programs are skipped: switching to one needs a decision.
            let rices: Vec<Rice> = apply::all(&p).into_iter().filter_map(|(_, r)| r.ok()).filter(|r| r.code().is_empty()).collect();
            ensure!(!rices.is_empty(), "there are no rices");
            let now = apply::current().and_then(|(id, _)| rices.iter().position(|r| r.id == id));
            let n = rices.len();
            let to = match (now, step) { (None, _) => 0, (Some(i), "next") => (i + 1) % n, (Some(i), _) => (i + n - 1) % n };
            apply::apply(&p, &rices[to], &options)?;
            println!("{}", rices[to].m.name);
        }
        "back" => apply::back(&Places::new()?)?,
        "install" => {
            let r = share::install(&Places::new()?, Path::new(word(1, "file")?), flag("--replace"))?;
            println!("Added {}. To use it: saphirre-rice apply {}", r.m.name, r.id);
            if !r.code().is_empty() { println!("This is a full rice: it contains programs. Look at who made it before you use it."); }
        }
        "export" => {
            let r = apply::find(&Places::new()?, word(1, "rice")?)?;
            let file = words.get(2).map_or_else(|| format!("{}.rice", r.id), |f| f.to_string());
            share::export(&r, Path::new(&file))?;
            println!("Saved {file}");
        }
        "remove" => apply::remove(&Places::new()?, word(1, "rice")?)?,
        "check" => {
            let r = Rice::load(&Path::new(word(1, "folder")?).canonicalize()?)?;
            let weak = r.weak_contrast();
            ensure!(weak.is_empty(), "hard to read: {}", weak.join("; "));
            println!("{} is fine", r.m.name);
        }
        "new" => {
            let p = Places::new()?;
            let id = word(1, "name")?;
            let (from, _) = apply::current().context("no rice is in use; start one with: saphirre-rice apply NAME")?;
            let from = apply::find(&p, &from)?;
            ensure!(from.code().is_empty(), "{} contains programs; copy its folder by hand", from.m.name);
            let to = saphirre_rice::share::start(&p, &from, id)?;
            println!("Your rice is in {}. Change rice.toml, then run: saphirre-rice apply {id}", to.display());
        }
        // For building packages: every rice in a folder, into a data folder such as /usr/share.
        "build" => {
            let (from, to) = (Path::new(word(1, "folder")?), Path::new(word(2, "target")?));
            for e in std::fs::read_dir(from)? {
                let dir = e?.path();
                if !dir.is_dir() || dir.file_name().is_some_and(|n| n.to_string_lossy().starts_with(['.', '_'])) { continue; }
                let r = Rice::load(&dir)?;
                let weak = r.weak_contrast();
                ensure!(weak.is_empty(), "{}: hard to read: {}", r.id, weak.join("; "));
                build(&r, &format!("rice-{}", r.id), to)?;
                println!("built {}", r.id);
            }
        }
        // Also for packages: the settings that make one rice the default of the whole system.
        "defaults" => {
            let r = Rice::load(&Path::new(word(1, "folder")?).canonicalize()?)?;
            theme::defaults(&r, &format!("rice-{}", r.id), &mut saphirre_rice::out::Out::new(word(2, "target")?.into()))?;
        }
        "help" => println!("{HELP}"),
        o => bail!("unknown command {o}\n\n{HELP}"),
    }
    Ok(())
}

fn wallpaper_file(p: &Places, r: &Rice) -> Option<String> {
    let w = &r.m.wallpaper;
    if let Some(f) = &w.file { return Some(r.dir.join(f).to_string_lossy().into_owned()); }
    let name = w.installed.as_ref()?;
    [p.data.join("wallpapers"), "/usr/share/wallpapers".into()].iter().map(|d| d.join(name).join("contents/images")).find_map(|d| {
        std::fs::read_dir(d).ok()?.flatten().map(|e| e.path()).max_by_key(|f| f.metadata().map_or(0, |m| m.len()))
    }).map(|f| f.to_string_lossy().into_owned())
}
