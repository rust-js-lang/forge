use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};
struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "forge-fixture-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(root.join("test/corpus")).unwrap();
        for name in ["a.rs", "b.rs", "c.rs", "b.js"] {
            fs::write(root.join("test/corpus").join(name), "").unwrap();
        }
        fs::write(
            root.join("test/corpus.test.ts"),
            r#"import {test,expect} from "bun:test";
import {writeFileSync as write} from "node:fs";
function editSource(){ write("test/corpus/a.rs","edited"); }
test("worker invocation",()=>{
expect(process.env.RUST_JS_CASES).toBe("2/2");
if (process.env.FORGE_FIXTURE_EDIT) editSource();
expect(process.env.BLESS).toBeUndefined();
expect(process.env.RUST_JS_SNAPSHOTS).toBeUndefined();
});"#,
        )
        .unwrap();
        for args in [
            vec!["init", "-q"],
            vec!["add", "test"],
            vec![
                "-c",
                "user.name=fixture",
                "-c",
                "user.email=fixture@example.invalid",
                "commit",
                "--no-gpg-sign",
                "-qm",
                "fixture",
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
    fn cli(&self, cmd: &str, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_forge"))
            .arg(cmd)
            .arg(&self.0)
            .args(args)
            .env("BLESS", "1")
            .env("RUST_JS_SNAPSHOTS", "only")
            .output()
            .unwrap()
    }
    fn head(&self) -> String {
        String::from_utf8(
            Command::new("git")
                .current_dir(&self.0)
                .args(["rev-parse", "HEAD"])
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
        .trim()
        .into()
    }
}
#[test]
fn plans_nonempty_round_robin_parts() {
    let f = Fixture::new();
    let head = f.head();
    let plan = f.cli("plan", &["2"]);
    assert!(plan.status.success());
    assert_eq!(
        String::from_utf8(plan.stdout).unwrap(),
        format!("commit\tpart\tcases\n{head}\t1/2\t2\n{head}\t2/2\t1\n")
    );
    for n in ["0", "4", "-1"] {
        assert!(!f.cli("plan", &[n]).status.success())
    }
}
#[test]
fn refuses_invalid_requests_before_bun() {
    let f = Fixture::new();
    let head = f.head();
    for part in ["0/2", "3/2", "1/4", "01/2", "1/2:list", "2/2/2"] {
        let result = f.cli("run", &[&head, part]);
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).starts_with("forge:"));
    }
    assert!(!f.cli("run", &["wrong", "2/2"]).status.success());
    fs::write(f.0.join("untracked"), "").unwrap();
    assert!(!f.cli("run", &[&head, "2/2"]).status.success());
}
#[test]
fn runs_bun_and_propagates_failure() {
    let f = Fixture::new();
    let head = f.head();
    let ok = f.cli("run", &[&head, "2/2"]);
    assert!(ok.status.success(), "{ok:?}");
    let bad = f.cli("run", &[&head, "1/2"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("part 1/2 failed"));
}

#[test]
fn rejects_source_changes_during_a_passing_run() {
    let f = Fixture::new();
    let result = Command::new(env!("CARGO_BIN_EXE_forge"))
        .arg("run")
        .arg(&f.0)
        .args([&f.head(), "2/2"])
        .env("FORGE_FIXTURE_EDIT", "1")
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("uncommitted changes"));
}

#[test]
fn aggregate_requires_exact_membership_and_one_environment() {
    let f = Fixture::new();
    let head = f.head();
    let dir = f.0.join(".git");
    let one = dir.join("one.json");
    let two = dir.join("two.json");
    let receipt = serde_json::json!({"run":"trial","commit":head,"binary":"d".repeat(64),
        "node":"v26","bun":"1.4.5","rustc":"1.100","part":"1/2","times":{"a.rs":1,"c.rs":2}});
    fs::write(&one, receipt.to_string()).unwrap();
    let verify = || {
        f.cli(
            "verify",
            &[
                &head,
                "trial",
                "2",
                one.to_str().unwrap(),
                two.to_str().unwrap(),
            ],
        )
    };
    let mut second = receipt.clone();
    second["part"] = "2/2".into();
    second["times"] = serde_json::json!({"b.rs":0.1});
    fs::write(&two, second.to_string()).unwrap();
    assert!(verify().status.success());
    for (key, value) in [
        ("times", serde_json::json!({})),
        ("times", serde_json::json!({"a.rs":1})),
        ("part", "1/2".into()),
        ("run", "previous".into()),
        ("commit", "stale".into()),
        ("node", "v25".into()),
        ("binary", "missing".into()),
    ] {
        let mut bad = second.clone();
        bad[key] = value;
        fs::write(&two, bad.to_string()).unwrap();
        assert!(!verify().status.success(), "{bad}");
    }
}

#[cfg(unix)]
#[test]
fn fleet_runs_all_hosts_and_rejects_a_failed_session() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let bin = f.0.join(".git/bin");
    fs::create_dir(&bin).unwrap();
    let ssh = bin.join("ssh");
    fs::write(&ssh, r#"#!/bin/sh
set -eu
cat >/dev/null
for arg; do
  case "$arg" in
    broken) exit 255 ;;
    1/2) times='{"a.rs":1,"c.rs":1}' ;;
    2/2) times='{"b.rs":1}' ;;
  esac
done
printf '{"part":"%s","binary":"%064d","times":%s,"node":"26","bun":"1","rustc":"1"}' "$arg" 0 "$times"
"#).unwrap();
    fs::set_permissions(&ssh, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(f.0.join(".git/info/exclude"), "/target/\n").unwrap();
    let fleet = |host: &str| {
        Command::new(env!("CARGO_BIN_EXE_forge"))
            .arg("fleet")
            .arg(&f.0)
            .args(["worker1", host])
            .env(
                "PATH",
                format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()),
            )
            .output()
            .unwrap()
    };
    let ok = fleet("worker2");
    assert!(ok.status.success(), "{ok:?}");
    for bad in ["broken", "worker1", "-oProxyCommand=false", "bad name"] {
        assert!(!fleet(bad).status.success());
    }
}

#[test]
fn watch_tracks_content_deletion_and_untracked_files_but_ignores_builds() {
    let f = Fixture::new();
    let input = || {
        let output = f.cli("inputs", &[]);
        assert!(output.status.success(), "{output:?}");
        output.stdout
    };
    let base = input();
    fs::write(f.0.join(".git/info/exclude"), "/target/\n").unwrap();
    fs::create_dir(f.0.join("target")).unwrap();
    fs::write(f.0.join("target/compiler"), "a").unwrap();
    assert_eq!(base, input());
    let path = f.0.join("test/corpus/a.rs");
    fs::write(&path, "ab").unwrap();
    let changed = input();
    assert_ne!(changed, base);
    fs::write(&path, "cd").unwrap();
    assert_ne!(changed, input());
    fs::write(&path, "ab").unwrap();
    assert_eq!(changed, input());
    fs::remove_file(&path).unwrap();
    assert_ne!(changed, input());
    fs::write(&path, "").unwrap();
    assert_eq!(base, input());
    fs::write(f.0.join("test/corpus/new.rs"), "").unwrap();
    assert_ne!(base, input());
}

#[test]
fn watch_rechecks_an_edit_made_during_a_run() {
    use std::{process::Stdio, thread::sleep, time::Duration};
    let f = Fixture::new();
    fs::create_dir(f.0.join("scripts")).unwrap();
    fs::create_dir(f.0.join("target")).unwrap();
    fs::write(f.0.join(".git/info/exclude"), "/target/\n").unwrap();
    fs::write(
        f.0.join("scripts/forgeRun.ts"),
        r#"
import { existsSync } from "node:fs";
if (!existsSync("target/first")) {
  await Bun.write("target/first","1");
  await Bun.write("test/corpus/a.rs","new source");
} else {
  await Bun.write("target/second","2");
}
await Bun.write(process.argv[3],"{}");
"#,
    )
    .unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_forge"))
        .arg("watch")
        .arg(&f.0)
        .arg("a.rs")
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    for _ in 0..100 {
        if f.0.join("target/second").exists() {
            break;
        }
        sleep(Duration::from_millis(100));
    }
    sleep(Duration::from_millis(250));
    let _ = child.kill();
    let result = child.wait_with_output().unwrap();
    let log = String::from_utf8_lossy(&result.stderr);
    assert!(
        log.contains("superseded") && log.contains("passed"),
        "{log}"
    );
}
