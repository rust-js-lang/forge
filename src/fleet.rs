use super::{Result, corpus, revision};
use serde_json::Value;
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

// OpenSSH constructs a remote shell command. Arguments are internal literals,
// numeric IDs, validated Git hashes or per-run alphanumeric worker IDs.
fn ssh(host: &str, args: &[&str]) -> Result<Value> {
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
        ])
        .args(args)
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
        return Err(format!("SSH failed ({})", result.status).into());
    }
    Ok(serde_json::from_slice(&result.stdout)?)
}

fn dispatch(
    host: &str,
    commit: &str,
    part: &str,
    run: &str,
    machine: &str,
    path: &str,
) -> Result<()> {
    let mut receipt = ssh(host, &["run", run, commit, part, machine])?;
    if receipt["part"] != part
        || receipt["commit"] != commit
        || receipt["run"] != run
        || receipt["machine"] != machine
    {
        return Err("worker identity or assignment changed".into());
    }
    receipt["host"] = host.into();
    fs::File::create_new(path)?.write_all(&serde_json::to_vec(&receipt)?)?;
    eprintln!("{host} finished {part}");
    Ok(())
}

pub fn doctor(root: &Path, hosts: &[String]) -> Result<()> {
    preflight(root, hosts)?;
    println!("{} workers ready", hosts.len());
    Ok(())
}

fn preflight(root: &Path, hosts: &[String]) -> Result<(String, Vec<String>)> {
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
    let answers = thread::scope(|scope| {
        let probes = hosts
            .iter()
            .map(|host| scope.spawn(|| ssh(host, &["probe", &run]).map_err(|e| e.to_string())))
            .collect::<Vec<_>>();
        probes
            .into_iter()
            .map(|p| p.join().unwrap())
            .collect::<Vec<_>>()
    });
    let mut machines = Vec::new();
    let mut first = None;
    let mut errors = Vec::new();
    for (host, answer) in hosts.iter().zip(answers) {
        let data = match answer {
            Ok(data) => data,
            Err(e) => {
                errors.push(format!("{host}: {e}"));
                continue;
            }
        };
        let machine = data["machine"].as_str().unwrap_or_default();
        if machine.is_empty() || !machine.bytes().all(|c| c.is_ascii_alphanumeric()) {
            errors.push(format!("{host}: malformed worker ID"));
            continue;
        }
        if machines.iter().any(|m| m == machine) {
            errors.push(format!("{host}: two aliases resolve to the same machine"));
            continue;
        }
        let [Some(arch), Some(node), Some(bun)] =
            ["arch", "node", "bun"].map(|key| data[key].as_str().filter(|v| !v.is_empty()))
        else {
            errors.push(format!("{host}: missing runtime information"));
            continue;
        };
        eprintln!("{host}  {arch}  Node {node}  Bun {bun}");
        let versions = (arch.to_owned(), node.to_owned(), bun.to_owned());
        if first.get_or_insert(versions.clone()) != &versions {
            errors.push(format!(
                "{host}: architecture, Node or Bun differs from first worker"
            ));
        }
        machines.push(machine.to_owned());
    }
    if !errors.is_empty() {
        return Err(errors.join("\n").into());
    }
    Ok((run, machines))
}

pub fn execute(root: &Path, hosts: &[String], row: &mut Value) -> Result<()> {
    let commit = revision(root)?;
    let count = hosts.len();
    let (run, machines) = preflight(root, hosts)?;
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
                let machine = &machines[i];
                let (commit, run) = (&commit, &run);
                scope.spawn(move || {
                    dispatch(host, commit, &part, run, machine, path)
                        .map_err(|e| format!("{host}: {e}"))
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
