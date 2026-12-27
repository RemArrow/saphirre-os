//! Going through the wallpapers without changing anything else.
use crate::apply::{Places, quiet, script};
use anyhow::{Context, Result, anyhow, ensure};
use std::fs;
use std::path::{Path, PathBuf};

const PICTURES: [&str; 5] = ["png", "jpg", "jpeg", "webp", "svg"];

/// Wallpaper packages and single pictures in `folder`, sorted by name.
fn inside(folder: &Path) -> Vec<PathBuf> {
    let picture = |p: &Path| p.extension().and_then(|e| e.to_str()).is_some_and(|e| PICTURES.contains(&e.to_lowercase().as_str()));
    let mut found: Vec<PathBuf> = fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')))
        .filter(|p| if p.is_dir() { p.join("contents/images").is_dir() } else { picture(p) })
        .collect();
    found.sort();
    found
}

/// The system's, those in ~/.local/share/wallpapers, and the pictures in the folder Wallpapers of the person's pictures.
pub fn all(p: &Places) -> Vec<PathBuf> {
    let mut folders = vec![PathBuf::from("/usr/share/wallpapers"), p.data.join("wallpapers")];
    // Without a pictures folder this prints the home folder.
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let pictures = quiet("xdg-user-dir", &["PICTURES"]).map(PathBuf::from).ok().filter(|d| d.is_absolute() && *d != home).unwrap_or_else(|| home.join("Pictures"));
    folders.push(pictures.join("Wallpapers"));
    folders.iter().flat_map(|f| inside(f)).collect()
}

/// Which of `all` Plasma means by `image`: a path or file URL, to a package or to a picture inside one.
fn position(all: &[PathBuf], image: &str) -> Option<usize> {
    let image = image.trim().trim_start_matches("file://").trim_end_matches('/');
    let exact = |i: &str| all.iter().position(|w| w == Path::new(i));
    exact(image).or_else(|| image.split_once("/contents/images").and_then(|(package, _)| exact(package)))
        // A name alone is an installed package.
        .or_else(|| all.iter().position(|w| w.file_name().is_some_and(|n| n == image)))
}

pub fn step(p: &Places, forward: bool) -> Result<PathBuf> {
    let all = all(p);
    ensure!(!all.is_empty(), "there are no wallpapers");
    let now = script("var d = desktops().filter(d => d.screen >= 0)[0]; if (d) { d.currentConfigGroup = ['Wallpaper', 'org.kde.image', 'General']; print(d.readConfig('Image')); }")
        .context("the desktop is not running")?;
    let n = all.len();
    let to = match position(&all, &now) { None => 0, Some(i) if forward => (i + 1) % n, Some(i) => (i + n - 1) % n };
    saphirre_kde::look::wallpaper(&all[to].to_string_lossy(), None).map_err(|e| anyhow!(e))?;
    Ok(all[to].clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_wallpaper_in_use() {
        let all: Vec<PathBuf> = ["/usr/share/wallpapers/Next", "/usr/share/wallpapers/Saphirre", "/home/a/Pictures/Wallpapers/sea side.jpg"].map(PathBuf::from).into();
        for (image, at) in [
            ("file:///usr/share/wallpapers/Saphirre/", Some(1)),
            ("/usr/share/wallpapers/Saphirre/contents/images/3840x2160.png\n", Some(1)),
            ("Next", Some(0)),
            ("file:///home/a/Pictures/Wallpapers/sea side.jpg", Some(2)),
            ("file:///somewhere/else.png", None),
            ("", None),
        ] {
            assert_eq!(position(&all, image), at, "{image:?}");
        }
    }
}
