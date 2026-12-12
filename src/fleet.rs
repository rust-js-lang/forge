use super::{Result, corpus, revision};
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

fn dispatch(host: &str, commit: &str, part: &str, run: &str, path: &str) -> Result<()> {
    let mut child = Command::new("ssh")
        .args([
            "-T",
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=10",
            "-o",
            "ServerAliveInterval=15",
            "-o",
            "ServerAliveCountMax=3",
            host,
            "sh",
            "-s",
            "--",
            commit,
            part,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let sent = child
        .stdin
        .take()
        .unwrap()
        .write_all(include_bytes!("remote.sh"));
    let result = child.wait_with_output()?;
    sent?;
    if !result.status.success() {
        return Err(format!("{host}: {}", result.status).into());
    }
    let mut receipt: serde_json::Value = serde_json::from_slice(&result.stdout)?;
    if receipt["part"] != part {
        return Err("worker returned different part".into());
    }
    receipt["run"] = run.into();
    receipt["commit"] = commit.into();
    receipt["host"] = host.into();
    fs::File::create_new(path)?.write_all(&serde_json::to_vec(&receipt)?)?;
    eprintln!("{host} finished {part}");
    Ok(())
}

pub fn execute(root: &Path, hosts: &[String], row: &mut serde_json::Value) -> Result<()> {
    let commit = revision(root)?;
    let count = hosts.len();
    let mut unique = HashSet::new();
    if count == 0
        || count > corpus::size(root)?
        || hosts.iter().any(|h| {
            h.is_empty()
                || h.starts_with('-')
                || !h
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
                || !unique.insert(h)
        })
    {
        return Err("provide distinct SSH host aliases".into());
    }
    let run = SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_nanos()
        .to_string();
    let dir = root.join("target/forge").join(&run);
    fs::create_dir_all(&dir)?;
    let files: Vec<_> = (1..=count)
        .map(|i| dir.join(format!("{i}.json")).display().to_string())
        .collect();
    eprintln!("receipts: {}", dir.display());
    let errors = thread::scope(|scope| {
        let handles: Vec<_> = hosts
            .iter()
            .zip(&files)
            .enumerate()
            .map(|(i, (host, path))| {
                let part = format!("{}/{count}", i + 1);
                let (commit, run) = (&commit, &run);
                scope.spawn(move || {
                    dispatch(host, commit, &part, run, path).map_err(|e| format!("{host}: {e}"))
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|h| h.join().unwrap().err())
            .collect::<Vec<_>>()
    });
    if !errors.is_empty() {
        return Err(errors.join("\n").into());
    }
    corpus::verify(root, &commit, &run, &count.to_string(), &files, row)
}
