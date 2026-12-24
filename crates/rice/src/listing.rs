//! All rices as JSON, with what is needed to draw a small picture of each.
use crate::apply::{self, Places};
use crate::design;
use crate::model::{Colors, Length, Panel, Rice};
use serde_json::{Map, Value, json};

pub fn colors(c: &Colors) -> Value {
    Value::Object(design::list(c).iter().map(|(n, c)| (if *n == "accent-text" { "accentText" } else { n }.to_string(), Value::from(c.to_string()))).collect::<Map<_, _>>())
}

pub fn json(p: &Places) -> String {
    let now = apply::current().map(|(id, _)| id);
    let word = |v: &dyn std::fmt::Debug| format!("{v:?}").to_lowercase();
    let list: Vec<Value> = apply::all(p).iter().map(|(id, r)| match r {
        // Broken ones are the user's own work in progress: say what is wrong.
        Err(e) => json!({ "id": id, "name": id, "own": true, "error": format!("{e:#}") }),
        Ok(r) => {
            let m = &r.m;
            let default = [Panel::default()];
            let panels: Vec<Value> = if m.panels.is_empty() { &default[..] } else { &m.panels }.iter()
                .map(|p| json!({ "edge": word(&p.edge), "size": p.size, "floating": p.floating, "fit": p.length == Length::Fit, "align": word(&p.align) })).collect();
            json!({
                "id": id, "name": m.name, "author": m.author, "description": m.description, "current": now.as_ref() == Some(id),
                "own": !r.dir.starts_with(apply::SYSTEM), "file": r.dir.join("rice.toml").to_string_lossy(), "code": r.code(),
                "corner": word(&m.shape.corner), "size": m.shape.size, "border": m.shape.border, "colors": colors(&m.colors),
                "panels": panels, "wallpaper": wallpaper(p, r),
            })
        }
    }).collect();
    Value::from(list).to_string()
}

fn wallpaper(p: &Places, r: &Rice) -> Option<String> {
    let w = &r.m.wallpaper;
    if let Some(f) = &w.file { return Some(r.dir.join(f).to_string_lossy().into_owned()); }
    let name = w.installed.as_ref()?;
    [p.data.join("wallpapers"), "/usr/share/wallpapers".into()].iter().map(|d| d.join(name).join("contents/images")).find_map(|d| {
        // The biggest picture is the one that isn't cut for phones or old screens.
        std::fs::read_dir(d).ok()?.flatten().map(|e| e.path()).max_by_key(|f| f.metadata().map_or(0, |m| m.len()))
    }).map(|f| f.to_string_lossy().into_owned())
}
