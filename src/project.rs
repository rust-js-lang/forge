//! Trusted, local, argv-only task graphs. No remote dispatch or result cache.
mod budget;
use crate::{Result, git, monitor, progress, watch};
use budget::{Schedule, Size};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io,
    os::fd::AsRawFd,
    os::unix::{
        fs::{MetadataExt, OpenOptionsExt},
        process::CommandExt,
    },
    path::Path,
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u32,
    budget: Option<Size>,
    jobs: usize,
    tasks: Vec<Task>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Task {
    name: String,
    reserve: Option<Size>,
    #[serde(default)]
    cargo_jobs: bool,
    argv: Vec<String>,
    timeout_seconds: u64,
    #[serde(default = "grace")]
    grace_seconds: u64,
    #[serde(default)]
    needs: Vec<String>,
    #[serde(default)]
    resources: Vec<String>,
}

fn grace() -> u64 {
    10
}

fn name(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.starts_with(|c: char| c.is_ascii_alphabetic())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}

impl Manifest {
    fn plan(&self, target: &str) -> Result<Vec<&Task>> {
        if !matches!((self.version, self.budget), (1, None) | (2, Some(_)))
            || self.budget.is_some_and(|b| !b.valid())
            || !(1..=16).contains(&self.jobs)
            || !(1..=128).contains(&self.tasks.len())
        {
            return Err(
                "expected forge.json v1 or v2 with a positive budget, 1..16 jobs and 1..128 tasks"
                    .into(),
            );
        }
        let mut names = BTreeSet::new();
        for t in &self.tasks {
            if !match (self.budget, t.reserve) {
                (Some(b), Some(r)) => r.valid() && r.fits(b),
                (None, None) => !t.cargo_jobs,
                _ => false,
            } || !name(&t.name)
                || !names.insert(&t.name)
                || self
                    .tasks
                    .iter()
                    .any(|other| other.name != t.name && other.name.eq_ignore_ascii_case(&t.name))
                || t.argv.is_empty()
                || t.argv[0].is_empty()
                || t.argv.iter().any(|s| s.contains('\0'))
                || !(1..=86400).contains(&t.timeout_seconds)
                || !(1..=120).contains(&t.grace_seconds)
                || [&t.needs, &t.resources].iter().any(|v| {
                    v.iter().any(|s| !name(s)) || v.iter().collect::<BTreeSet<_>>().len() != v.len()
                })
            {
                return Err(format!("invalid or duplicate task {:?}", t.name).into());
            }
        }
        let mut ordered = vec![];
        while !names.is_empty() {
            let Some(t) = self.tasks.iter().find(|t| {
                names.contains(&t.name)
                    && t.needs
                        .iter()
                        .all(|d| ordered.iter().any(|p: &&Task| p.name == *d))
            }) else {
                return Err(format!("missing dependency or cycle in {names:?}").into());
            };
            names.remove(&t.name);
            ordered.push(t);
        }
        if !ordered.iter().any(|t| t.name == target) {
            return Err(format!("missing task {target}").into());
        }
        let mut wanted = BTreeSet::from([target]);
        for t in ordered.iter().rev() {
            if wanted.contains(t.name.as_str()) {
                wanted.extend(t.needs.iter().map(String::as_str));
            }
        }
        ordered.retain(|t| wanted.contains(t.name.as_str()));
        Ok(ordered)
    }
}

fn config(root: &Path) -> Result<Option<Vec<u8>>> {
    let path = root.join("forge.json");
    match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Ok(m) if m.is_file() && m.len() <= 128 * 1024 => Ok(Some(fs::read(path)?)),
        Ok(_) => Err("forge.json must be a regular file of at most 128 KiB".into()),
        Err(e) => Err(e.into()),
    }
}

static STOP: AtomicBool = AtomicBool::new(false);
extern "C" fn stop(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}
fn stopped() -> bool {
    STOP.load(Ordering::Relaxed)
}

fn stable(root: &Path, raw: &[u8]) -> Result<()> {
    if config(root)?.as_deref() != Some(raw) {
        return Err("forge.json changed, review it and restart".into());
    }
    Ok(())
}

pub fn dispatch(cmd: &str, root: &Path, args: &[String]) -> Result<bool> {
    // Receipt verification has at least four arguments after ROOT.
    if !matches!(
        cmd,
        "build" | "check" | "watch" | "verify" | "task" | "plan"
    ) || (cmd == "verify" && args.len() >= 4)
        || (cmd == "plan" && args.first().is_some_and(|s| s.parse::<usize>().is_ok()))
    {
        return Ok(false);
    }
    let Some(raw) = config(root)? else {
        if matches!(cmd, "watch" | "check" | "build")
            && Command::new("git")
                .current_dir(root)
                .args(["ls-files", "--error-unmatch", "--", "forge.json"])
                .output()?
                .status
                .success()
        {
            return Err("tracked forge.json missing".into());
        }
        return Ok(false);
    };
    let target = match (cmd, args) {
        ("build", []) => "build",
        ("check" | "watch", []) => "check",
        ("verify", []) => "verify",
        ("verify", [flag]) if flag == "--full" => "full",
        ("task" | "plan", [id]) => id,
        ("plan", [id, flag]) if flag == "--resources" => id,
        _ => return Err("unexpected project arguments".into()),
    };
    if !git(root, &["rev-parse", "--show-prefix"])?.is_empty()
        || git(root, &["ls-files", "--error-unmatch", "--", "forge.json"])? != "forge.json"
    {
        return Err("expected a project root with tracked forge.json".into());
    }
    let manifest: Manifest = serde_json::from_slice(&raw)?;
    let tasks = manifest.plan(target)?;
    let schedule = Schedule::new(&manifest, &tasks)?;
    if cmd == "plan" && args.len() == 2 {
        println!("{}", serde_json::to_string_pretty(&schedule)?);
        return Ok(true);
    }
    if cmd == "plan" {
        println!(
            "{}",
            serde_json::to_string_pretty(&tasks.iter().map(|t| &t.name).collect::<Vec<_>>())?
        );
        return Ok(true);
    }
    if !Command::new("git")
        .current_dir(root)
        .args(["check-ignore", "-q", "target/forge/runs/probe.json"])
        .status()?
        .success()
    {
        return Err("ignore target/forge/ before running tasks".into());
    }
    // Worktree metadata survives cargo clean and other output removal.
    let dir = std::path::PathBuf::from(git(root, &["rev-parse", "--absolute-git-dir"])?);
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags(libc::O_NOFOLLOW)
        .open(dir.join("forge-tasks.lock"))?;
    lock.try_lock()
        .map_err(|e| format!("cannot reserve project tasks: {e}"))?;
    let held = lock.metadata()?;
    let current = dir.join("forge-tasks.lock").symlink_metadata()?;
    if !held.is_file() || (held.dev(), held.ino()) != (current.dev(), current.ino()) {
        return Err("worktree lock changed".into());
    }
    let binary = format!("{:x}", Sha256::digest(fs::read(std::env::current_exe()?)?));
    for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        if unsafe { libc::signal(signal, stop as *const () as libc::sighandler_t) } == libc::SIG_ERR
        {
            return Err(io::Error::last_os_error().into());
        }
    }
    let mut previous = String::new();
    let mut last = String::new();
    loop {
        if stopped() {
            return Err("project interrupted".into());
        }
        stable(root, &raw)?;
        let before = watch::inputs(root)?;
        if cmd != "watch" || (before == previous && before != last) {
            let dirty =
                !git(root, &["status", "--porcelain=v1", "--untracked-files=all"])?.is_empty();
            let strict = tasks
                .iter()
                .any(|t| matches!(t.name.as_str(), "verify" | "full"));
            if strict && dirty {
                return Err("verification requires a clean checkout".into());
            }
            let mode = format!("task/{target}");
            let outcome = monitor::track(root, &mode, |profile, row| {
                row["manifest"] = json!(format!("{:x}", Sha256::digest(&raw)));
                row["forge_sha256"] = json!(binary);
                row["forge_version"] = json!(env!("CARGO_PKG_VERSION"));
                row["input"] = json!(before);
                row["provisional"] = json!(dirty || cmd == "watch");
                row["requested"] = json!(cmd);
                let logs = profile.with_extension("logs");
                fs::create_dir(&logs)?;
                if manifest.version == 2 {
                    row["schedule"] = json!(schedule);
                }
                let result = run(root, &tasks, &schedule, &lock, &logs, row, &raw);
                if stopped() {
                    row["status"] = json!("interrupted");
                    return Err("project interrupted".into());
                }
                if stable(root, &raw).is_err()
                    || watch::inputs(root)? != before
                    || (strict
                        && !git(root, &["status", "--porcelain=v1", "--untracked-files=all"])?
                            .is_empty())
                {
                    row["status"] = json!("superseded");
                    return Err("inputs changed during execution".into());
                }
                if stopped() {
                    row["status"] = json!("interrupted");
                    return Err("project interrupted".into());
                }
                result?;
                if tasks
                    .iter()
                    .any(|task| !logs.join(format!("{}.log", task.name)).is_file())
                {
                    return Err("project logs removed during execution".into());
                }
                Ok(())
            });
            if cmd != "watch" {
                outcome?;
                return Ok(true);
            }
            stable(root, &raw)?;
            let after = watch::inputs(root)?;
            if after == before {
                last = before.clone()
            } else {
                last.clear()
            }
            if let Err(e) = outcome {
                progress::progress(format!("Forge check: {e}"));
            }
        }
        previous = before;
        thread::sleep(Duration::from_millis(600));
    }
}

struct Active<'a> {
    task: &'a Task,
    child: Child,
    began: Instant,
    abort: Option<Instant>,
}

fn launch(root: &Path, t: &Task, lock: &File, logs: &Path, schedule: &Schedule) -> Result<Child> {
    let log = File::create_new(logs.join(format!("{}.log", t.name)))?;
    let mut cmd = Command::new(&t.argv[0]);
    if let Some(n) = schedule.jobs_for(t) {
        cmd.env("CARGO_BUILD_JOBS", n.to_string());
    }
    cmd.args(&t.argv[1..])
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .process_group(0);
    let fd = lock.as_raw_fd();
    // Keep the checkout fenced while a direct task survives supervisor loss.
    unsafe {
        cmd.pre_exec(move || {
            if libc::fcntl(fd, libc::F_SETFD, 0) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    Ok(cmd.spawn()?)
}

// Observe exit without releasing the process-group ID. A command must own
// and join its children. Stop any strays before another task can use the lane.
fn poll(child: &mut Child) -> io::Result<Option<std::process::ExitStatus>> {
    let pid = child.id();
    let mut info = unsafe { std::mem::zeroed::<libc::siginfo_t>() };
    let result = unsafe {
        libc::waitid(
            libc::P_PID,
            pid,
            &mut info,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    if unsafe { info.si_pid() } == 0 {
        return Ok(None);
    }
    unsafe {
        libc::kill(-(pid as i32), libc::SIGKILL);
    }
    let status = child.wait()?;
    for _ in 0..100 {
        if unsafe { libc::kill(-(pid as i32), 0) } == -1
            && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
        {
            return Ok(Some(status));
        }
        thread::sleep(Duration::from_millis(10));
    }
    Err(io::Error::other("could not verify process group exit"))
}

fn run(
    root: &Path,
    tasks: &[&Task],
    schedule: &Schedule,
    lock: &File,
    logs: &Path,
    row: &mut Value,
    raw: &[u8],
) -> Result<()> {
    let start = Instant::now();
    let mut pending = tasks.to_vec();
    let mut done = BTreeSet::new();
    let mut active: Vec<Active> = vec![];
    let mut failed = false;
    let mut spans = vec![];
    loop {
        while !failed && !stopped() && active.len() < schedule.jobs {
            let Some(i) = pending.iter().position(|t| {
                t.needs.iter().all(|d| done.contains(d))
                    && schedule.admits(t, active.iter().map(|a| a.task))
                    && !active
                        .iter()
                        .any(|a| a.task.resources.iter().any(|r| t.resources.contains(r)))
            }) else {
                break;
            };
            if stable(root, raw).is_err() {
                failed = true;
                break;
            }
            let t = pending.remove(i);
            let began = Instant::now();
            progress::progress(format!(
                "Forge starting {} ({}/{}.log)",
                t.name,
                logs.display(),
                t.name
            ));
            match launch(root, t, lock, logs, schedule) {
                Ok(child) => active.push(Active {
                    task: t,
                    child,
                    began,
                    abort: None,
                }),
                Err(e) => {
                    spans.push(json!({"part":t.name,"status":"spawn_error","error":e.to_string(),"argv":t.argv,"start":began.duration_since(start).as_secs_f64(),"seconds":0}));
                    progress::progress(format!("{}: {e}", t.name));
                    failed = true;
                }
            }
        }
        if active.is_empty() {
            break;
        }
        active.retain_mut(|a| {
            let t = a.task;
            let pid = a.child.id() as i32;
            if a.abort.is_none()
                && (stopped() || a.began.elapsed() >= Duration::from_secs(t.timeout_seconds))
            {
                a.abort = Some(Instant::now());
                // SIGINT lets Python harnesses unwind their cleanup contexts.
                unsafe {
                    libc::kill(-pid, libc::SIGINT);
                }
            }
            if a.abort
                .is_some_and(|at| at.elapsed() > Duration::from_secs(t.grace_seconds))
            {
                unsafe {
                    libc::kill(-pid, libc::SIGKILL);
                }
            }
            let status = match poll(&mut a.child) {
                Ok(None) => return true,
                Ok(Some(s)) => s,
                Err(e) if e.kind()==io::ErrorKind::Interrupted => return true,
                Err(e) => {
                    failed = true;
                    spans.push(json!({"part":t.name,"argv":t.argv,"status":"wait_error","error":e.to_string(),"seconds":a.began.elapsed().as_secs_f64()}));
                    progress::progress(format!("{} wait: {e}", t.name));
                    return false;
                }
            };
            let state = if stopped() {
                "interrupted"
            } else if a.abort.is_some() {
                "timeout"
            } else if status.success() {
                "passed"
            } else {
                "failed"
            };
            if state == "passed" {
                done.insert(&t.name);
            } else {
                failed = true;
            }
            let log = logs.join(format!("{}.log", t.name));
            let seconds = a.began.elapsed().as_secs_f64();
            spans.push(
                json!({"part":t.name,"argv":t.argv,"status":state,"exit":status.code(),"log":log,
                "start":a.began.duration_since(start).as_secs_f64(),"seconds":seconds}),
            );
            progress::progress(format!("Forge {} {state} in {seconds:.2}s", t.name));
            false
        });
        thread::sleep(Duration::from_millis(25));
    }
    row["profile"] =
        json!({"spans":spans,"not_run":pending.iter().map(|t|&t.name).collect::<Vec<_>>()});
    if failed || done.len() != tasks.len() {
        return Err(format!("project tasks incomplete, see {}", logs.display()).into());
    }
    Ok(())
}
