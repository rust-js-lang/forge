// Edit feedback is provisional. A stable Git observation does not prove that
// the working tree was immutable for the entire run.
use super::{Result, git};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, ErrorKind},
    path::Path,
    process::Command,
    thread::sleep,
    time::Duration,
};

fn field(hash: &mut Sha256, bytes: &[u8]) {
    hash.update((bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
}

// Git supplies the committed baseline and changed paths. Read only those
// files. Neither target/ churn nor another editor saving identical bytes
// should start an additional sweep.
pub fn inputs(root: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    field(
        &mut hash,
        git(root, &["rev-parse", "--verify", "HEAD"])?.as_bytes(),
    );
    let status = Command::new("git")
        .current_dir(root)
        .args([
            "--no-optional-locks",
            "status",
            "--porcelain=v1",
            "--no-renames",
            "--untracked-files=all",
            "-z",
        ])
        .output()?;
    if !status.status.success() {
        return Err(String::from_utf8_lossy(&status.stderr).into_owned().into());
    }
    for row in status.stdout.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let name = std::str::from_utf8(row.get(3..).ok_or("malformed Git status")?)?;
        field(&mut hash, name.as_bytes());
        let file = root.join(name);
        let stat = match file.symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound => {
                field(&mut hash, b"missing");
                continue;
            }
            other => other?,
        };
        if stat.is_symlink() {
            field(&mut hash, b"link");
            field(
                &mut hash,
                fs::read_link(file)?.as_os_str().as_encoded_bytes(),
            );
        } else if stat.is_file() {
            field(&mut hash, b"file");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                hash.update((stat.permissions().mode() & 0o111).to_le_bytes());
            }
            let mut bytes = Sha256::new();
            io::copy(&mut fs::File::open(file)?, &mut bytes)?;
            field(&mut hash, &bytes.finalize());
        } else {
            return Err(format!("unsupported working tree input {name}").into());
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}

pub fn watch(root: &Path, cases: &[String]) -> Result<()> {
    if !root.join("scripts/forgeRun.ts").is_file()
        || !git(root, &["rev-parse", "--show-prefix"])?.is_empty()
    {
        return Err("expected a Rust.js checkout with Forge support".into());
    }
    let mut last = String::new();
    let mut previous = String::new();
    loop {
        let now = inputs(root)?;
        if now != last && now == previous {
            let mut cmd = Command::new(std::env::current_exe()?);
            if cases.is_empty() {
                cmd.arg("check").arg(root).arg("--limit=900");
            } else {
                cmd.arg("corpus").arg(root).args(cases);
            }
            eprintln!("Forge checking {}", &now[..12]);
            let result = cmd.status()?;
            let fresh = inputs(root)?;
            if fresh != now {
                eprintln!(
                    "Forge superseded {}. Checking the latest edit next.",
                    &now[..12]
                );
                last.clear();
            } else {
                eprintln!(
                    "Forge {} {}",
                    &now[..12],
                    if result.success() { "passed" } else { "failed" }
                );
                last = now.clone();
            }
        }
        previous = now;
        sleep(Duration::from_millis(600));
    }
}
