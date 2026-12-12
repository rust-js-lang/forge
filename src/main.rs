use std::{
    env,
    error::Error,
    fs,
    path::Path,
    process::{Command, ExitCode},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const USAGE: &str = "usage: forge plan ROOT PARTS | forge run ROOT COMMIT INDEX/PARTS";

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git").current_dir(root).args(args).output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

fn revision(root: &Path) -> Result<String> {
    if !git(root, &["rev-parse", "--show-prefix"])?.is_empty()
        || !root.join("test/corpus.test.ts").is_file()
    {
        return Err("expected a Rust.js checkout root".into());
    }
    if !git(root, &["status", "--porcelain=v1", "--untracked-files=all"])?.is_empty() {
        return Err("worker checkout contains uncommitted changes".into());
    }
    git(root, &["rev-parse", "--verify", "HEAD"])
}

fn case_count(root: &Path) -> Result<usize> {
    let mut count = 0;
    for item in fs::read_dir(root.join("test/corpus"))? {
        let item = item?;
        if item.file_name().to_string_lossy().ends_with(".rs") {
            if !item.file_type()?.is_file() {
                return Err("expected regular corpus files".into());
            }
            count += 1;
        }
    }
    Ok(count)
}

fn number(s: &str, max: usize) -> Result<usize> {
    let n = s.parse::<usize>()?;
    if n == 0 || n > max || n.to_string() != s {
        return Err(format!("expected an integer in 1..={max}, got {s}").into());
    }
    Ok(n)
}

fn execute() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, path, total] if cmd == "plan" => {
            let root = Path::new(path);
            let commit = revision(root)?;
            let count = case_count(root)?;
            let parts = number(total, count)?;
            println!("commit\tpart\tcases");
            for i in 1..=parts {
                let size = count / parts + usize::from(i <= count % parts);
                println!("{commit}\t{i}/{parts}\t{size}");
            }
        }
        [cmd, path, commit, part] if cmd == "run" => {
            let root = Path::new(path);
            if revision(root)? != *commit {
                return Err("worker HEAD differs from plan".into());
            }
            let (index, total) = part.split_once('/').ok_or(USAGE)?;
            let parts = number(total, case_count(root)?)?;
            number(index, parts)?;
            let mut test = Command::new("bun");
            for (key, _) in env::vars_os() {
                if key == "BLESS" || key.to_string_lossy().starts_with("RUST_JS_") {
                    test.env_remove(key);
                }
            }
            let status = test
                .current_dir(root)
                .env("RUST_JS_CASES", part)
                .args(["test", "test/corpus.test.ts"])
                .status()?;
            if !status.success() {
                return Err(format!("part {part} failed ({status})").into());
            }
            if revision(root)? != *commit {
                return Err("worker HEAD changed during execution".into());
            }
            println!("corpus part {part} passed at {commit}");
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}
fn main() -> ExitCode {
    match execute() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("forge: {err}");
            ExitCode::FAILURE
        }
    }
}
