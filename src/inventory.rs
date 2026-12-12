// A file can register any number of tests. Only count names observed by
// Rust.js, and keep the observed revision separate from the local inventory.
use super::{Result, corpus, git};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    process::Command,
};

fn nightly(file: &Path, head: Option<&str>) -> Result<Value> {
    let data: Value = serde_json::from_slice(&fs::read(file)?)?;
    let commit = data["commit"]
        .as_str()
        .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("missing nightly revision")?;
    let run = data["run"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("missing nightly run")?;
    let mut files = BTreeSet::new();
    let mut names = BTreeSet::new();
    for item in data["tests"]
        .as_array()
        .ok_or("missing nightly test list")?
    {
        let file = item["file"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("missing test file")?;
        let name = item["name"].as_str().ok_or("missing test name")?;
        files.insert(file);
        names.insert((file, name));
    }
    if names.is_empty() {
        return Err("empty nightly report".into());
    }
    Ok(
        json!({"commit":commit,"run":run,"same_head":Some(commit)==head,"files_with_names":files.len(),"distinct_file_name_pairs":names.len()}),
    )
}

pub fn show(root: &Path, report: Option<&String>) -> Result<()> {
    let out = Command::new("cargo")
        .current_dir(root)
        .args(["metadata", "--no-deps", "--locked", "--format-version=1"])
        .output()?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned().into());
    }
    let meta: Value = serde_json::from_slice(&out.stdout)?;
    let packages = meta["packages"].as_array().ok_or("missing packages")?;
    let mut kinds = BTreeMap::new();
    for pkg in packages {
        for target in pkg["targets"].as_array().ok_or("missing targets")? {
            *kinds
                .entry(target["kind"][0].as_str().unwrap_or("other"))
                .or_insert(0usize) += 1;
        }
    }
    let reference = fs::read_to_string(root.join("test/rustc-inventory.txt"))
        .ok()
        .map(|s| {
            s.lines()
                .filter(|line| !line.starts_with('#') && !line.is_empty())
                .count()
        });
    let files = fs::read_dir(root.join("test"))?
        .collect::<std::io::Result<Vec<_>>>()?
        .iter()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".test.ts"))
        .count();
    let head = git(root, &["rev-parse", "HEAD"]).ok();
    let default = root.join("target/test-times/test-times.json");
    let path = report
        .map(Path::new)
        .or_else(|| default.exists().then_some(default.as_path()));
    let observed = path.map(|p| nightly(p, head.as_deref())).transpose()?;
    let data = json!({
       "head":head,"workspace_packages":packages.len(),"workspace_targets":kinds.values().sum::<usize>(),
       "by_kind":kinds,"bun_test_files":files,"corpus_cases":corpus::size(root)?,
       "rustc_reference_tests":reference,"nightly":observed
    });
    println!("{}", serde_json::to_string_pretty(&data)?);
    Ok(())
}
