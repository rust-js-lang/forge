use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

struct Project(PathBuf);
impl Drop for Project {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap()
    }
}

fn task(name: &str, needs: &[&str], script: &str) -> Value {
    json!({"name":name,"argv":["sh","-ec",script],"needs":needs,"timeout_seconds":8})
}
impl Project {
    fn new(tasks: Value) -> Self {
        let root = std::env::temp_dir().join(format!(
            "forge-project-{}-{:?}",
            std::process::id(),
            thread::current().id()
        ));
        fs::create_dir(&root).unwrap();
        fs::write(
            root.join("forge.json"),
            json!({"version":1,"jobs":2,"tasks":tasks}).to_string(),
        )
        .unwrap();
        fs::write(root.join(".gitignore"), "target/\n").unwrap();
        for args in [
            vec!["init", "-q"],
            vec!["add", "."],
            vec![
                "-c",
                "user.name=Test",
                "-c",
                "user.email=t@example.invalid",
                "-c",
                "core.hooksPath=/dev/null",
                "commit",
                "--no-gpg-sign",
                "-qm",
                "project",
            ],
        ] {
            assert!(
                Command::new("git")
                    .current_dir(&root)
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        Self(root)
    }
    fn cmd(&self, cmd: &str) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_forge"));
        c.arg(cmd).arg(&self.0);
        c
    }
    fn cli(&self, cmd: &str, args: &[&str], ok: bool) -> Output {
        let out = self.cmd(cmd).args(args).output().unwrap();
        assert_eq!(out.status.success(), ok, "{out:?}");
        out
    }
    fn report(&self) -> Value {
        serde_json::from_slice(&self.cli("json", &[], true).stdout).unwrap()
    }
    fn wait(&self, path: &str) {
        let start = Instant::now();
        while !self.0.join(path).exists() {
            assert!(start.elapsed() < Duration::from_secs(10), "{path}");
            thread::sleep(Duration::from_millis(30))
        }
    }
}

#[test]
fn graph_and_resource_limits() {
    let mut a = task(
        "a",
        &["seed"],
        "mkdir target/busy; sleep .1; rmdir target/busy",
    );
    let mut b = task(
        "b",
        &["seed"],
        "mkdir target/busy; sleep .1; rmdir target/busy",
    );
    a["resources"] = json!(["vm"]);
    b["resources"] = json!(["vm"]);
    let p = Project::new(json!([
        task("seed", &[], "mkdir target/once"),
        a,
        b,
        task(
            "c",
            &["seed"],
            "touch target/c; until test -f target/d; do sleep .05; done"
        ),
        task(
            "d",
            &["seed"],
            "touch target/d; until test -f target/c; do sleep .05; done"
        ),
        task("check", &["a", "b", "c", "d"], "echo ok"),
        task("verify", &["check"], "true"),
        task("full", &["verify"], "true")
    ]));
    p.cli("plan", &["full"], true);
    assert!(!p.0.join("target").exists());
    p.cli("verify", &["--full"], true);
    let row = p.report();
    assert_eq!(row["command"], "task/full");
    assert_eq!(row["status"], "passed");
    assert_eq!(row["profile"]["spans"].as_array().unwrap().len(), 8);
    assert!(row["manifest"].as_str().unwrap().len() == 64);
    assert!(p.0.join("target/once").is_dir());
    p.cli("dashboard", &[], true);
    p.cli("trace", &[], true);
}

#[test]
fn invalid_plan_cannot_start_even_valid_task() {
    let seed = task("check", &[], "touch ran");
    let p = Project::new(json!([seed]));
    p.cli("check", &["--limit=900"], false);
    p.cli("verify", &["--typo"], false);
    p.cli("watch", &["a.rs"], false);
    for tasks in [
        json!([]),
        json!([seed, seed]),
        json!([seed, task("unused", &["missing"], "true")]),
        json!([seed, task("cycle", &["cycle"], "true")]),
        json!([seed,{"name":"unused","argv":[],"timeout_seconds":1}]),
    ] {
        fs::write(
            p.0.join("forge.json"),
            json!({"version":1,"jobs":2,"tasks":tasks}).to_string(),
        )
        .unwrap();
        p.cli("check", &[], false);
    }
    for invalid in [
        r#"{"version":1,"version":1,"jobs":1,"tasks":[TASK]}"#,
        r#"{"version":2,"jobs":1,"tasks":[TASK]}"#,
        r#"{"version":1,"jobs":1,"extra":1,"tasks":[TASK]}"#,
    ] {
        fs::write(
            p.0.join("forge.json"),
            invalid.replace("TASK", &seed.to_string()),
        )
        .unwrap();
        p.cli("check", &[], false);
    }
    fs::rename(p.0.join("forge.json"), p.0.join("config")).unwrap();
    std::os::unix::fs::symlink("config", p.0.join("forge.json")).unwrap();
    p.cli("check", &[], false);
    assert!(!p.0.join("ran").exists());
}

#[test]
fn failures_drain_siblings_and_never_unlock_dependents() {
    let p = Project::new(json!([
        task("a", &[], "exit 7"),
        task("b", &[], "sleep .2; touch target/drained"),
        task("check", &["a", "b"], "touch ran")
    ]));
    p.cli("check", &[], false);
    assert!(p.0.join("target/drained").exists() && !p.0.join("ran").exists());
    let row = p.report();
    assert_eq!(row["profile"]["not_run"], json!(["check"]));
    assert_eq!(row["status"], "failed");
    p.cli("task", &["b"], true);
}

#[test]
fn dirty_feedback_is_provisional_and_verification_refuses_it() {
    let p = Project::new(json!([
        task("check", &[], "echo test"),
        task("verify", &[], "touch ran")
    ]));
    fs::write(p.0.join("dirty"), "dirty").unwrap();
    p.cli("verify", &[], false);
    assert!(!p.0.join("ran").exists());
    p.cli("check", &[], true);
    assert_eq!(p.report()["provisional"], true);
}

#[test]
fn timeout_and_signal_release_checkout() {
    let mut timed = task("short", &[], "exec sleep 90");
    timed["timeout_seconds"] = json!(1);
    let p = Project::new(json!([
        timed,
        task("long", &[], "echo $$ >target/pid; exec sleep 90"),
        task("check", &[], "true")
    ]));
    p.cli("task", &["short"], false);
    assert_eq!(p.report()["profile"]["spans"][0]["status"], "timeout");
    let mut child = p
        .cmd("task")
        .arg("long")
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    p.wait("target/pid");
    p.cli("check", &[], false);
    unsafe {
        libc::kill(child.id() as i32, libc::SIGTERM);
    }
    assert!(!child.wait().unwrap().success());
    assert_eq!(p.report()["status"], "interrupted");
    let pid = fs::read_to_string(p.0.join("target/pid"))
        .unwrap()
        .trim()
        .parse::<i32>()
        .unwrap();
    assert_eq!(unsafe { libc::kill(-pid, 0) }, -1);
    p.cli("check", &[], true);
}

#[test]
fn watch_supersedes_edits_and_stops_on_changed_commands() {
    let p = Project::new(json!([task(
        "check",
        &[],
        "if test -f edit; then touch target/latest; else touch target/ready; until test -f edit; do sleep .05; done; fi"
    )]));
    let mut child = p.cmd("watch").stderr(Stdio::null()).spawn().unwrap();
    p.wait("target/ready");
    fs::write(p.0.join("edit"), "edit").unwrap();
    p.wait("target/latest");
    let history = String::from_utf8(p.cli("history", &[], true).stdout).unwrap();
    assert!(history.contains("superseded"), "{history}");
    fs::write(
        p.0.join("forge.json"),
        json!({"version":1,"jobs":1,"tasks":[task("check",&[],"touch ran")]}).to_string(),
    )
    .unwrap();
    assert!(!child.wait().unwrap().success());
    assert!(!p.0.join("ran").exists());
}

#[test]
fn supervisor_loss_keeps_live_command_fenced() {
    let p = Project::new(json!([
        task(
            "active",
            &[],
            "touch target/alive; for i in $(seq 1 100); do test -f target/release && break; sleep .05; done; touch target/finished"
        ),
        task("check", &[], "true")
    ]));
    let mut owner = p
        .cmd("task")
        .arg("active")
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    p.wait("target/alive");
    owner.kill().unwrap();
    owner.wait().unwrap();
    p.cli("check", &[], false);
    fs::write(p.0.join("target/release"), "").unwrap();
    p.wait("target/finished");
    thread::sleep(Duration::from_millis(100));
    p.cli("check", &[], true);
}
#[test]
fn deleting_build_outputs_does_not_release_checkout() {
    let p = Project::new(json!([
        task(
            "active",
            &[],
            "rm -r target; touch .git/alive; while test ! -f .git/release; do sleep .05; done"
        ),
        task("check", &[], "true")
    ]));
    let mut owner = p
        .cmd("task")
        .arg("active")
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    p.wait(".git/alive");
    p.cli("check", &[], false);
    fs::write(p.0.join(".git/release"), "").unwrap();
    assert!(!owner.wait().unwrap().success());
    p.cli("check", &[], true);
}

#[test]
fn blocked_and_closed_diagnostics_cannot_prevent_timeout_or_save() {
    use std::io::Write;
    use std::os::fd::{AsRawFd, FromRawFd};
    let mut t = task("timed", &[], "exec sleep 30");
    t["timeout_seconds"] = json!(1);
    let p = Project::new(json!([t, task("check", &[], "true")]));
    let mut fds = [0; 2];
    assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
    let reader = unsafe { fs::File::from_raw_fd(fds[0]) };
    let mut writer = unsafe { fs::File::from_raw_fd(fds[1]) };
    let fd = writer.as_raw_fd();
    assert_eq!(
        unsafe { libc::fcntl(fd, libc::F_SETFL, libc::O_NONBLOCK) },
        0
    );
    while writer.write_all(&[b'x'; 4096]).is_ok() {}
    while writer.write_all(b"x").is_ok() {}
    assert_eq!(unsafe { libc::fcntl(fd, libc::F_SETFL, 0) }, 0);
    let mut proc = p
        .cmd("task")
        .arg("timed")
        .stderr(writer.try_clone().unwrap())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while proc.try_wait().unwrap().is_none() {
        assert!(start.elapsed() < Duration::from_secs(6));
        thread::sleep(Duration::from_millis(30));
    }
    assert_eq!(p.report()["profile"]["spans"][0]["status"], "timeout");
    drop(reader);
    assert!(p.cmd("check").stderr(writer).status().unwrap().success());
    assert_eq!(p.report()["status"], "passed");
}

#[test]
fn build_dispatch_and_worktree_lock() {
    let p = Project::new(json!([task("build", &[], "touch target/built")]));
    p.cli("build", &["--offline"], false);
    assert!(!p.0.join("target/built").exists());
    p.cli("build", &[], true);
    assert!(p.0.join("target/built").exists());
    let lock = fs::File::open(p.0.join(".git/forge-tasks.lock")).unwrap();
    lock.try_lock().unwrap();
    p.cli("build", &[], false);
    let linked = p.0.join("target/other");
    assert!(
        Command::new("git")
            .current_dir(&p.0)
            .args(["worktree", "add", "-q", "--detach"])
            .arg(&linked)
            .status()
            .unwrap()
            .success()
    );
    let other = Project(linked);
    other.cli("build", &[], true);
    assert!(other.0.join("target/built").exists());
    assert_eq!(other.report()["forge_sha256"].as_str().unwrap().len(), 64);
}

#[test]
fn term_during_final_git_read_invalidates_success() {
    use std::os::unix::fs::PermissionsExt;
    let p = Project::new(json!([task("verify", &[], "touch target/ran")]));
    let git = p.0.join(".git/git");
    fs::write(
        &git,
        r#"#!/bin/sh
if test -e target/ran && test "$1" = status; then
    touch target/blocked
    for i in $(seq 1 100); do test -e target/resume && break; sleep .05; done
fi
exec /usr/bin/git "$@"
"#,
    )
    .unwrap();
    fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).unwrap();
    let mut owner = p
        .cmd("verify")
        .env(
            "PATH",
            format!("{}/.git:{}", p.0.display(), std::env::var("PATH").unwrap()),
        )
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    p.wait("target/blocked");
    unsafe {
        libc::kill(owner.id() as i32, libc::SIGTERM);
    }
    fs::write(p.0.join("target/resume"), "").unwrap();
    assert!(!owner.wait().unwrap().success());
    assert_eq!(p.report()["status"], "interrupted");
    p.cli("verify", &[], true);
}

#[test]
fn resource_plan_and_receipts_match_and_old_graphs_stay_strict() {
    let path = "forge.json";
    let p = Project::new(json!([]));
    let mut tasks = json!([
        task("check", &[], "echo $CARGO_BUILD_JOBS >target/jobs"),
        task("large", &["check"], "touch ran")
    ]);
    tasks[0]["cargo_jobs"] = json!(true);
    tasks[0]["reserve"] = json!({"cpus":2,"memory_mib":16});
    tasks[1]["reserve"] = json!({"cpus":1,"memory_mib":u32::MAX});
    let mut data =
        json!({"version":2,"jobs":2,"budget":{"cpus":2,"memory_mib":u32::MAX},"tasks":tasks});
    let write = |spec: &Value| fs::write(p.0.join(path), spec.to_string()).unwrap();
    write(&data);
    p.cli("task", &["large"], false);
    assert!(!p.0.join("target").exists());
    assert!(
        !p.cmd("check")
            .env("CARGO_BUILD_JOBS", "bogus")
            .status()
            .unwrap()
            .success()
    );
    let plan: Value = serde_json::from_slice(
        &p.cmd("plan")
            .args(["check", "--resources"])
            .env("CARGO_BUILD_JOBS", "1")
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    assert_eq!(plan["reservations"]["check"]["cpus"], 1);
    assert!(!p.0.join("target").exists());
    assert!(
        p.cmd("check")
            .env("CARGO_BUILD_JOBS", "1")
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(fs::read_to_string(p.0.join("target/jobs")).unwrap(), "1\n");
    assert_eq!(p.report()["schedule"], plan);
    for bad in [
        json!(0),
        json!(-1),
        json!(3),
        json!(4294967296u64),
        Value::Null,
    ] {
        data["tasks"][1]["reserve"]["cpus"] = bad;
        write(&data);
        p.cli("check", &[], false);
    }
    data["tasks"][1]["reserve"]["cpus"] = json!(1);
    data["version"] = json!(1);
    write(&data);
    p.cli("check", &[], false);
}

#[test]
fn ram_limits_parallelism_and_failed_spawn_drains_admitted_tasks() {
    let p = Project::new(json!([]));
    let mut list = json!([
        task(
            "a",
            &[],
            "mkdir target/exclusive; sleep .15; rmdir target/exclusive"
        ),
        task(
            "b",
            &[],
            "mkdir target/exclusive; sleep .15; rmdir target/exclusive"
        ),
        task("check", &["a", "b"], "touch target/checked"),
        task("broken", &["check"], "false"),
    ]);
    list[3]["argv"] = json!(["./no-such-command"]);
    for t in list.as_array_mut().unwrap() {
        t["reserve"] = json!({"cpus":1,"memory_mib":25});
    }
    fs::write(
        p.0.join("forge.json"),
        json!({"version":2,"jobs":4,"budget":{"cpus":16,"memory_mib":40},"tasks":list}).to_string(),
    )
    .unwrap();
    p.cli("task", &["broken"], false);
    assert_eq!(p.report()["profile"]["spans"][3]["status"], "spawn_error");
    assert!(p.0.join("target/checked").exists());
    p.cli("check", &[], true);
}

#[test]
fn cargo_caps_are_local_and_compare_rejects_unlike_schedules() {
    let p = Project::new(json!([]));
    let mut a = task("compile", &[], "echo $CARGO_BUILD_JOBS >target/inside");
    let mut b = task(
        "check",
        &["compile"],
        "echo $CARGO_BUILD_JOBS >target/outside",
    );
    for t in [&mut a, &mut b] {
        t["reserve"] = json!({"cpus":1,"memory_mib":16});
    }
    a["cargo_jobs"] = json!(true);
    let mut spec = json!({"version":2,"jobs":2,"budget":{"cpus":2,"memory_mib":64},"tasks":[a,b]});
    fs::write(p.0.join("forge.json"), spec.to_string()).unwrap();
    assert!(
        p.cmd("check")
            .env("CARGO_BUILD_JOBS", "5")
            .status()
            .unwrap()
            .success()
    );
    for (name, want) in [("inside", "1\n"), ("outside", "5\n")] {
        assert_eq!(
            fs::read_to_string(p.0.join("target").join(name)).unwrap(),
            want
        );
    }
    let first = p.report();
    let id = first["id"].as_str().unwrap();
    p.cli("compare", &[id, id], true);
    let mut changed = first.clone();
    changed["schedule"]["host"]["cpus"] = json!(0);
    let file = p.0.join(format!("target/forge/runs/{id}.json"));
    p.cli("check", &[], true);
    let second = p.report();
    let other = second["id"].as_str().unwrap();
    p.cli("compare", &[id, other], true);
    fs::write(file, changed.to_string()).unwrap();
    p.cli("compare", &[id, other], false);
    spec["tasks"][0]["timeout_seconds"] = json!(1);
    spec["tasks"][0]["argv"] = json!(["sleep", "20"]);
    fs::write(p.0.join("forge.json"), spec.to_string()).unwrap();
    p.cli("check", &[], false);
    assert_eq!(p.report()["profile"]["spans"][0]["status"], "timeout");
    assert_eq!(p.report()["profile"]["not_run"], json!(["check"]));
}
