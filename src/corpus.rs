// The Rust.js runner owns the build and tests. Forge binds its receipt to a
// revision and run, and checks coverage independently at the coordinator.
use super::{Result, number, revision};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, io::Write, path::Path, process::Command};

fn cases(root: &Path) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for item in fs::read_dir(root.join("test/corpus"))? {
        let item = item?;
        let name = item
            .file_name()
            .into_string()
            .map_err(|_| "non-UTF8 filename")?;
        if name.ends_with(".rs") {
            if !item.file_type()?.is_file() {
                return Err("expected regular corpus files".into());
            }
            names.push(name)
        }
    }
    names.sort();
    if names.is_empty() {
        return Err("empty corpus".into());
    }
    Ok(names)
}

pub fn size(root: &Path) -> Result<usize> {
    Ok(cases(root)?.len())
}

fn identity(root: &Path, commit: &str) -> Result<()> {
    if revision(root)? != commit {
        return Err("checkout revision differs from plan".into());
    }
    Ok(())
}

pub fn run(root: &Path, args: &[String], row: &mut Value) -> Result<()> {
    let scratch = root
        .canonicalize()?
        .join("target")
        .join(format!("forge-worker-{}.json", std::process::id()));
    let mut cmd = Command::new("bun");
    cmd.current_dir(root).arg("scripts/forgeRun.ts");
    let binding = match args {
        [mode, commit, id, part, file] if mode == "worker" => {
            identity(root, commit)?;
            if id.is_empty() || Path::new(file).exists() {
                return Err("expected new receipt path and run ID".into());
            }
            cmd.arg(part).arg(&scratch);
            Some((commit, id, file))
        }
        [mode, only @ ..] if mode == "corpus" => {
            cmd.env_remove("FORGE_BINARY_SHA256")
                .arg("1/1")
                .arg(&scratch)
                .args(only);
            None
        }
        _ => return Err("expected corpus [CASE ...] or worker COMMIT RUN ID/TOTAL FILE".into()),
    };
    if scratch.exists() {
        return Err("stale worker output".into());
    }
    let status = cmd.status()?;
    if !status.success() {
        return Err(format!("corpus failed: {status}").into());
    }
    let data = fs::read(&scratch)?;
    fs::remove_file(&scratch)?;
    let mut report: Value = serde_json::from_slice(&data)?;
    for key in ["profile", "times", "part", "binary", "bun", "rustc", "node"] {
        row[key] = report[key].clone();
    }
    if let Some((commit, id, file)) = binding {
        identity(root, commit)?;
        report["commit"] = json!(commit);
        report["run"] = json!(id);
        fs::File::create_new(file)?.write_all(&serde_json::to_vec(&report)?)?;
    }
    Ok(())
}

pub fn verify(
    root: &Path,
    commit: &str,
    id: &str,
    total: &str,
    files: &[String],
    summary: &mut Value,
) -> Result<()> {
    identity(root, commit)?;
    let names = cases(root)?;
    let count = number(total, names.len())?;
    if id.is_empty() || files.len() != count {
        return Err("need exactly one receipt per part and a run ID".into());
    }
    let mut seen = BTreeSet::new();
    let mut environment = None;
    let mut workers = vec![];
    for file in files {
        let row: Value = serde_json::from_slice(&fs::read(file)?)?;
        if row["commit"] != commit || row["run"] != id {
            return Err("stale receipt".into());
        }
        let (i, n) = row["part"]
            .as_str()
            .and_then(|p| p.split_once('/'))
            .ok_or("missing part")?;
        let index = number(i, count)?;
        if n != total || !seen.insert(index) {
            return Err("duplicate or mismatched part".into());
        }
        let mut versions = vec![];
        for key in ["rustc", "node", "bun"] {
            versions.push(
                row[key]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or("missing runtime")?
                    .to_owned(),
            );
        }
        if environment.get_or_insert(versions.clone()) != &versions {
            return Err("mixed toolchains".into());
        }
        let binary = row["binary"].as_str().ok_or("missing compiler")?;
        if binary.len() != 64 || !binary.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("invalid binary digest".into());
        }
        if let Ok(expected) = std::env::var("FORGE_BINARY_SHA256")
            && expected != binary
        {
            return Err("wrong shared compiler".into());
        }
        let times = row["times"].as_object().ok_or("missing observations")?;
        let expected = names
            .iter()
            .skip(index - 1)
            .step_by(count)
            .collect::<BTreeSet<_>>();
        if expected != times.keys().collect()
            || times
                .values()
                .any(|v| !v.as_f64().is_some_and(|n| n >= 0.0))
        {
            return Err(format!("wrong cases or times for part {index}").into());
        }
        workers.push(row);
    }
    summary["workers"] = json!(workers);
    summary["run"] = json!(id);
    println!(
        "verified {} cases at {commit} across {count} parts for {id}",
        names.len()
    );
    Ok(())
}
