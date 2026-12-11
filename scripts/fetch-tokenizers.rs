use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug)]
struct Asset {
    model_id: String,
    source_url: String,
    asset_path: PathBuf,
    asset_sha256: String,
}

fn field(entry: &str, name: &str) -> Option<String> {
    entry.lines().map(str::trim).find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == name).then(|| value.trim().trim_matches('"').to_string())
    })
}

fn assets(registry: &str) -> Result<Vec<Asset>, String> {
    registry
        .split("[[models]]")
        .skip(1)
        .filter(|entry| field(entry, "source_url").is_some())
        .map(|entry| {
            Ok(Asset {
                model_id: field(entry, "model_id").ok_or("missing model_id")?,
                source_url: field(entry, "source_url").ok_or("missing source_url")?,
                asset_path: PathBuf::from(field(entry, "asset_path").ok_or("missing asset_path")?),
                asset_sha256: field(entry, "asset_sha256").ok_or("missing asset_sha256")?,
            })
        })
        .collect()
}

fn run(command: &mut Command) -> Result<(), String> {
    let status = command.status().map_err(|err| err.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("command exited with {status}"))
    }
}

fn sha256(path: &Path) -> Result<String, String> {
    let output = Command::new("sha256sum")
        .arg(path)
        .output()
        .map_err(|err| err.to_string())?;
    if !output.status.success() {
        return Err("sha256sum failed".to_string());
    }
    String::from_utf8(output.stdout)
        .map_err(|err| err.to_string())?
        .split_whitespace()
        .next()
        .map(str::to_string)
        .ok_or_else(|| "sha256sum returned no hash".to_string())
}

fn fetch(root: &Path, asset: &Asset) -> Result<(String, u64), String> {
    let path = root.join(&asset.asset_path);
    if path.exists() {
        let actual = sha256(&path)?;
        if actual != asset.asset_sha256 {
            return Err(format!("{} has the wrong pinned sha256", path.display()));
        }
        let bytes = std::fs::metadata(&path).map_err(|err| err.to_string())?.len();
        return Ok((actual, bytes));
    }
    let parent = path.parent().ok_or("asset path has no parent")?;
    std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    let temporary = path.with_extension("download");
    run(Command::new("curl")
        .args(["--fail", "--location", "--silent", "--show-error"])
        .args(["--connect-timeout", "20", "--max-time", "300"])
        .arg(&asset.source_url)
        .arg("--output")
        .arg(&temporary))?;
    let actual = sha256(&temporary)?;
    if actual != asset.asset_sha256 {
        return Err(format!(
            "{} downloaded sha256 {actual}, expected {}",
            asset.model_id, asset.asset_sha256
        ));
    }
    std::fs::rename(&temporary, &path).map_err(|err| err.to_string())?;
    let bytes = std::fs::metadata(&path).map_err(|err| err.to_string())?.len();
    Ok((actual, bytes))
}

fn main() -> Result<(), String> {
    let registry_path = PathBuf::from("crates/recount/tokenizers.toml");
    let registry = std::fs::read_to_string(&registry_path).map_err(|err| err.to_string())?;
    let root = registry_path.parent().ok_or("registry has no parent")?;
    for asset in assets(&registry)? {
        let (hash, bytes) = fetch(root, &asset)?;
        println!("model={} sha256={hash} bytes={bytes}", asset.model_id);
    }
    Ok(())
}
