mod corpus;
mod fleet;
mod inventory;
mod monitor;
mod progress;
mod project;
mod watch;
use std::{
    env,
    error::Error,
    path::Path,
    process::{Command, ExitCode},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const USAGE: &str = "usage: forge task ROOT NAME | plan ROOT NAME [--resources] | verify ROOT [--full] | {build|check|suite|mutations|corpus|watch|inputs} ROOT [ARGS...] | status ROOT | inventory ROOT [TEST_TIMES_JSON] | ci ROOT [RUN_ID] | dashboard ROOT | history ROOT | {report|trace|json} ROOT [ID] | compare ROOT OLD NEW | {doctor|fleet} ROOT HOST... | plan ROOT PARTS | run ROOT COMMIT INDEX/PARTS | worker ROOT COMMIT RUN PART FILE | verify ROOT COMMIT RUN COUNT FILE...";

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

fn number(s: &str, max: usize) -> Result<usize> {
    let n = s.parse::<usize>()?;
    if n == 0 || n > max || n.to_string() != s {
        return Err(format!("expected an integer in 1..={max}, got {s}").into());
    }
    Ok(n)
}

fn execute() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if let [cmd, path, rest @ ..] = args.as_slice() {
        let root = Path::new(path);
        if project::dispatch(cmd, root, rest)? {
            return Ok(());
        }
        match cmd.as_str() {
            "dashboard" | "history" | "report" | "compare" | "trace" | "json" => {
                return monitor::inspect(root, cmd, rest);
            }
            "ci" if rest.len() <= 1 => return monitor::ci(root, rest),
            "doctor" => return fleet::doctor(root, rest),
            "status" if rest.is_empty() => return monitor::status(root),
            "inventory" if rest.len() <= 1 => return inventory::show(root, rest.first()),
            "build" | "check" | "suite" | "mutations" | "worker" | "corpus" | "verify"
            | "fleet" => {
                return monitor::track(root, cmd, |profile, row| execute_args(&args, profile, row));
            }
            _ => (),
        }
    }
    execute_args(&args, Path::new(""), &mut serde_json::Value::Null)
}
fn execute_args(args: &[String], profile: &Path, row: &mut serde_json::Value) -> Result<()> {
    match args {
        [cmd, path, cases @ ..] if cmd == "watch" => watch::watch(Path::new(path), cases)?,
        [cmd, path] if cmd == "inputs" => println!("{}", watch::inputs(Path::new(path))?),
        [cmd, path, hosts @ ..] if cmd == "fleet" => fleet::execute(Path::new(path), hosts, row)?,
        [cmd, path, rest @ ..]
            if matches!(cmd.as_str(), "check" | "build" | "suite" | "mutations") =>
        {
            if cmd == "build" {
                return monitor::build(Path::new(path), rest, row);
            }
            let (program, prefix): (&str, &[&str]) = match cmd.as_str() {
                "check" => ("bun", &["run", "check:fast"]),
                "suite" => ("bun", &["run", "test"]),
                _ => ("bun", &["scripts/mutations.ts"]),
            };
            let status = Command::new(program)
                .current_dir(path)
                .args(prefix)
                .args(rest)
                .args(
                    (cmd != "mutations").then(|| format!("--forge-profile={}", profile.display())),
                )
                .status()?;
            if !status.success() {
                return Err(format!("{cmd} failed: {status}").into());
            }
        }

        [cmd, path, rest @ ..] if cmd == "corpus" || cmd == "worker" => {
            let mut call = vec![cmd.clone()];
            call.extend_from_slice(rest);
            corpus::run(Path::new(path), &call, row)?;
        }
        [cmd, path, commit, id, total, files @ ..] if cmd == "verify" => {
            corpus::verify(Path::new(path), commit, id, total, files, row)?
        }
        [cmd, path, total] if cmd == "plan" => {
            let root = Path::new(path);
            let commit = revision(root)?;
            let count = corpus::size(root)?;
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
            let parts = number(total, corpus::size(root)?)?;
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
    let status = match execute() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            progress::progress(format!("forge: {err}"));
            ExitCode::FAILURE
        }
    };
    progress::finish();
    status
}
