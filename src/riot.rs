//! Riot games: found in the Riot Client's own files, started through the Riot Client.
//!
//! - Installed games: one `<product>.<patchline>` folder each in `Riot Games/Metadata`.
//! - Launch: `RiotClientServices --launch-product=<product> --launch-patchline=<patchline>`,
//!   like the shortcuts made by Riot.

use crate::model::{Game, Source};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    if cfg!(windows) {
        std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| "C:\\ProgramData".into()).join("Riot Games")
    } else {
        "/Users/Shared/Riot Games".into()
    }
}

/// The Riot Client program, if installed.
pub fn client() -> Option<PathBuf> {
    client_in(&root())
}

fn client_in(root: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(root.join("RiotClientInstalls.json")).ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    ["rc_live", "rc_default"].iter().filter_map(|k| json.get(k)?.as_str()).map(PathBuf::from).find(|p| p.is_file())
}

pub fn launch_args(product: &str, patchline: &str) -> Vec<String> {
    vec![format!("--launch-product={product}"), format!("--launch-patchline={patchline}")]
}

pub fn scan() -> Vec<Game> {
    scan_in(&root())
}

fn scan_in(root: &Path) -> Vec<Game> {
    let Ok(entries) = std::fs::read_dir(root.join("Metadata")) else { return Vec::new() };
    let mut out: Vec<Game> = entries.flatten().filter_map(|e| game(&e.path())).collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

/// `dir` = `Metadata/valorant.live`. `None` if it is not a game, or not installed anymore.
fn game(dir: &Path) -> Option<Game> {
    let folder = dir.file_name()?.to_str()?;
    let (product, patchline) = folder.split_once('.')?;
    let settings = std::fs::read_to_string(dir.join(format!("{folder}.product_settings.yaml"))).ok()?;
    let get = |key: &str| settings.lines().find_map(|l| Some(l.strip_prefix(key)?.strip_prefix(':')?.trim().trim_matches('"')));
    if !Path::new(get("product_install_full_path")?).is_dir() {
        return None;
    }
    let mut name = match product {
        "valorant" => "VALORANT".to_string(),
        "league_of_legends" => "League of Legends".to_string(),
        "bacon" => "Legends of Runeterra".to_string(),
        _ => get("shortcut_name").map(|s| s.trim_end_matches(".lnk")).filter(|s| !s.is_empty()).unwrap_or(product).to_string(),
    };
    if patchline != "live" {
        name = format!("{name} ({patchline})");
    }
    Some(Game {
        id: format!("riot:{folder}"),
        name,
        source: Source::Riot { product: product.into(), patchline: patchline.into() },
        cover: None,
        icon: Some(dir.join(format!("{folder}.ico"))).filter(|p| p.is_file()),
        hidden: false,
        last_played: None,
        detected: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_games() {
        let root = std::env::temp_dir().join("gamelib-test-riot");
        let _ = std::fs::remove_dir_all(&root);
        let add = |folder: &str, install: &Path, shortcut: &str| {
            let dir = root.join("Metadata").join(folder);
            std::fs::create_dir_all(&dir).unwrap();
            let text = format!("product_install_full_path: \"{}\"\nsettings:\n    locale: \"fr_FR\"\nshortcut_name: \"{shortcut}\"\n", install.display());
            std::fs::write(dir.join(format!("{folder}.product_settings.yaml")), text).unwrap();
        };
        add("valorant.live", &root, "VALORANT.lnk");
        add("lion.beta", &root, "2XKO.lnk");
        add("league_of_legends.live", &root.join("removed"), "League of Legends.lnk");
        std::fs::create_dir_all(root.join("Metadata/Riot Client")).unwrap();
        let games = scan_in(&root);
        let got: Vec<_> = games.iter().map(|g| (g.id.as_str(), g.name.as_str())).collect();
        assert_eq!(got, vec![("riot:lion.beta", "2XKO (beta)"), ("riot:valorant.live", "VALORANT")]);
    }

    #[test]
    fn client_path() {
        let root = std::env::temp_dir().join("gamelib-test-riot-client");
        std::fs::create_dir_all(&root).unwrap();
        let exe = root.join("RiotClientServices.exe");
        std::fs::write(&exe, "").unwrap();
        let json = serde_json::json!({ "rc_live": root.join("missing.exe"), "rc_default": exe });
        std::fs::write(root.join("RiotClientInstalls.json"), json.to_string()).unwrap();
        assert_eq!(client_in(&root), Some(exe));
        assert_eq!(launch_args("valorant", "live"), vec!["--launch-product=valorant", "--launch-patchline=live"]);
    }
}
