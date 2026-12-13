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
