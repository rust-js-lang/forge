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
        fs::write(root.join(".git/info/exclude"), "/target/\n").unwrap();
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
    // An explicit receipt call must never load project commands.
    fs::write(f.0.join("forge.json"), "invalid").unwrap();
    assert!(
        Command::new("git")
            .current_dir(&f.0)
            .args(["add", "forge.json"])
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new("git")
            .current_dir(&f.0)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=t@example.invalid",
                "-c",
                "core.hooksPath=/dev/null",
                "commit",
                "--no-gpg-sign",
                "-qm",
                "manifest"
            ])
            .status()
            .unwrap()
            .success()
    );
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
while [ "$1" != sh ]; do host=$1; shift; done
shift 3
mode=$1; run=$2
case "$host" in broken) exit 255 ;; esac
if [ "$mode" = probe ]; then
  case "$host" in
    duplicate) host=worker1 ;;
    mixed) version=2 ;;
  esac
  printf '{"machine":"%s","bun":"%s","node":"26","arch":"arm64"}' "$host" "${version:-1}"
  exit
fi
echo "$host" >>"$MARKER"
commit=$3; part=$4
case "$part" in
  1/2) times='{"a.rs":1,"c.rs":1}' ;;
  2/2) times='{"b.rs":1}' ;;
esac
case "$host" in
  stale) run=previous ;;
  wrong) commit=other ;;
  switched) host=worker1 ;;
esac
printf '{"machine":"%s","run":"%s","commit":"%s","part":"%s","binary":"%064d","times":%s,"node":"26","bun":"1","rustc":"1"}' "$host" "$run" "$commit" "$part" 0 "$times"
"#).unwrap();
    fs::set_permissions(&ssh, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(f.0.join(".git/info/exclude"), "/target/\n").unwrap();
    let marker = f.0.join(".git/dispatched");
    let fleet = |command: &str, host: &str| {
        Command::new(env!("CARGO_BIN_EXE_forge"))
            .arg(command)
            .env("MARKER", &marker)
            .arg(&f.0)
            .args(["worker1", host])
            .env(
                "PATH",
                format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()),
            )
            .output()
            .unwrap()
    };
    assert!(fleet("doctor", "worker2").status.success());
    for bad in [
        "broken",
        "duplicate",
        "mixed",
        "worker1",
        "-oProxyCommand=false",
        "bad name",
    ] {
        assert!(!fleet("fleet", bad).status.success());
        assert!(!marker.exists(), "work started despite {bad}");
    }
    let ok = fleet("fleet", "worker2");
    assert!(ok.status.success(), "{ok:?}");
    assert_eq!(fs::read_to_string(&marker).unwrap().lines().count(), 2);
    for bad in ["stale", "wrong", "switched"] {
        assert!(!fleet("fleet", bad).status.success());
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

#[test]
fn monitor_keeps_failures_counts_and_worker_relative_traces() {
    let f = Fixture::new();
    fs::create_dir_all(f.0.join("scripts")).unwrap();
    fs::write(
        f.0.join("scripts/forgeRun.ts"),
        r#"
import {writeFileSync} from "node:fs";
const [part,path,name]=process.argv.slice(2);
if(name==="fail.rs")process.exit(1);
writeFileSync(path,JSON.stringify({part,times:{[name]:0.25},profile:{
available:3,selected:1,build:0.1,tests:2,artifacts:5,fresh:3,
spans:[{part:"first",start:0.5,seconds:1.25,bun:true,counts:{passed:15,failed:0,skipped:2}},
{part:"other",start:0,seconds:1,bun:true}]}}));"#,
    )
    .unwrap();
    let run = |name: &str| {
        assert!(f.cli("corpus", &[name]).status.success());
        let report = String::from_utf8(f.cli("report", &[]).stdout).unwrap();
        assert!(
            report.contains(
                "15 ran (15 passed, 0 failed), 2 skipped registrations, 1 jobs without counts"
            ),
            "{report}"
        );
        assert!(report.contains("5 artifacts, 2 built, 3 fresh"));
        assert!(report.contains("1 verified cases / 1 assigned / 3 available"));
        let trace: serde_json::Value = serde_json::from_slice(&f.cli("trace", &[]).stdout).unwrap();
        assert_eq!(trace["traceEvents"][1]["dur"], 1250000.);
        let row: serde_json::Value = serde_json::from_slice(&f.cli("json", &[]).stdout).unwrap();
        assert_eq!(row["totals"]["bun"]["ran"], 15);
        assert_eq!(row["totals"]["bun"]["jobs_without_counts"], 1);
        assert_eq!(row["totals"]["verified_cases"], 1);
        row["id"].as_str().unwrap().to_string()
    };
    let a = run("a.rs");
    let b = run("a.rs");
    assert!(f.cli("compare", &[&a, &b]).status.success());
    let c = run("b.rs");
    assert!(!f.cli("compare", &[&a, &c]).status.success());
    assert!(!f.cli("corpus", &["fail.rs"]).status.success());
    assert!(
        String::from_utf8_lossy(&f.cli("history", &[]).stdout)
            .lines()
            .next()
            .unwrap()
            .contains("failed")
    );
    assert!(!f.cli("json", &["../outside"]).status.success());
}

#[test]
fn inventory_distinguishes_targets_from_build_events() {
    let f = Fixture::new();
    fs::create_dir(f.0.join("src")).unwrap();
    fs::write(f.0.join("src/main.rs"), "fn main(){}").unwrap();
    fs::write(
        f.0.join("Cargo.toml"),
        "[package]\nname='demo'\nversion='0.1.0'\nedition='2024'\n",
    )
    .unwrap();
    assert!(
        Command::new("cargo")
            .current_dir(&f.0)
            .args(["generate-lockfile", "--offline"])
            .status()
            .unwrap()
            .success()
    );
    let inv: serde_json::Value = serde_json::from_slice(&f.cli("inventory", &[]).stdout).unwrap();
    assert_eq!(inv["workspace_targets"], 1);
    assert_eq!(inv["corpus_cases"], 3);
    let path = f.0.join("nightly.json");
    fs::write(&path,serde_json::json!({"run":"37","commit":"a".repeat(40),"tests":[{"file":"a","name":"one"},{"file":"a","name":"one"},{"file":"b","name":"one"}]}).to_string()).unwrap();
    let report: serde_json::Value =
        serde_json::from_slice(&f.cli("inventory", &[path.to_str().unwrap()]).stdout).unwrap();
    assert_eq!(report["nightly"]["same_head"], false);
    assert_eq!(report["nightly"]["distinct_file_name_pairs"], 2);
    fs::write(&path, "{}").unwrap();
    assert!(
        !f.cli("inventory", &[path.to_str().unwrap()])
            .status
            .success()
    );
    for fresh in [0, 1] {
        let result = f.cli("build", &["--offline"]);
        assert!(result.status.success(), "{result:?}");
        let run: serde_json::Value = serde_json::from_slice(&f.cli("json", &[]).stdout).unwrap();
        assert_eq!(run["profile"]["fresh"], fresh);
    }
}

#[test]
fn status_separates_planned_cases_from_observed_files() {
    let f = Fixture::new();
    let dir = f.0.join("target/forge/run-abc");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("1"), "a.rs\nb.rs").unwrap();
    fs::write(dir.join("2"), "c.rs").unwrap();
    fs::write(dir.join("corpus-1-of-2.xml"), "<testsuites></testsuites>").unwrap();
    fs::write(dir.join("corpus-2-of-2.xml"), "<testsuites>").unwrap();
    let output = f.cli("status", &[]);
    assert!(output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("3 cases assigned, 1/2 reports closed")
    );
}

#[test]
fn dashboard_is_offline_and_does_not_interpret_job_names_as_html() {
    let f = Fixture::new();
    let dir = f.0.join("target/forge/runs");
    fs::create_dir_all(&dir).unwrap();
    let row = serde_json::json!({"schema":1,"id":"one","command":"check","status":"passed","seconds":3,
        "profile":{"spans":[{"part":"</script><img src=x>","seconds":2}]}});
    fs::write(dir.join("one.json"), row.to_string()).unwrap();
    assert!(f.cli("dashboard", &[]).status.success());
    let html = fs::read_to_string(f.0.join("target/forge/dashboard.html")).unwrap();
    assert!(!html.contains("<img src=x>"));
    assert!(html.contains("\\u003c/script>"));
    assert!(!html.contains("https://"));
    assert!(!html.contains("innerHTML"));
}

#[cfg(unix)]
#[test]
fn ci_import_reads_a_check_without_dispatching_or_double_counting() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let bin = f.0.join(".git/bin");
    fs::create_dir(&bin).unwrap();
    let gh = bin.join("gh");
    fs::write(&gh,r#"#!/bin/sh
set -eu
test "$1" = run
case "$2" in
  list) echo '[{"databaseId":42}]' ;;
  view)
    test "$3" = 42
    printf '{"attempt":%s,"databaseId":42,"workflowName":"Check","status":"completed","conclusion":"failure","createdAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:20Z","jobs":[{"name":"test (1/1)","status":"completed","conclusion":"failure","startedAt":"2026-01-01T00:00:01Z","completedAt":"2026-01-01T00:00:19Z"}]}' "$ATTEMPT" ;;
  download)
    test "$5" = junit-1
    mkdir -p "$7"
    echo '<testsuites tests="15" failures="1" skipped="2"></testsuites>' > "$7/a.xml" ;;
  *) exit 1 ;;
esac
"#).unwrap();
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o700)).unwrap();
    for attempt in [1, 1, 2] {
        let result = Command::new(env!("CARGO_BIN_EXE_forge"))
            .arg("ci")
            .arg(&f.0)
            .env("ATTEMPT", attempt.to_string())
            .env(
                "PATH",
                format!("{}:{}", bin.display(), std::env::var("PATH").unwrap()),
            )
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        let row: serde_json::Value = serde_json::from_slice(&f.cli("json", &[]).stdout).unwrap();
        assert_eq!(row["status"], "failed");
        assert_eq!(row["seconds"], 20);
        assert_eq!(row["profile"]["spans"][0]["seconds"], 18);
        let counts = &row["totals"]["bun"];
        assert_eq!(counts["jobs_without_counts"], attempt - 1);
        if attempt == 2 {
            assert!(counts["ran"].is_null());
        }
        if attempt == 1 {
            assert_eq!(counts["ran"], 13);
            assert_eq!(counts["failed"], 1);
        }
    }
    assert_eq!(
        fs::read_dir(f.0.join("target/forge/runs")).unwrap().count(),
        2
    );
    assert!(!f.cli("ci", &["--help"]).status.success());
}

#[cfg(unix)]
#[test]
fn remote_script_probes_without_writes_and_locks_a_real_checkout() {
    use std::{io::Write, os::unix::fs::PermissionsExt, process::Stdio};
    let f = Fixture::new();
    fs::write(f.0.join(".gitignore"), "/target/\n").unwrap();
    for args in [
        vec!["add", ".gitignore"],
        vec![
            "-c",
            "user.name=fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "--no-gpg-sign",
            "-qm",
            "ignore targets",
        ],
    ] {
        assert!(
            Command::new("git")
                .current_dir(&f.0)
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    }
    let home = f.0.join(".git/worker");
    let store = home.join(".cache/rust-js-forge");
    let bin = home.join(".bun/bin");
    fs::create_dir_all(&bin).unwrap();
    for (name, script) in [
        ("rustup", "exit 0"),
        (
            "bun",
            r#"case "$1" in
      --version) echo 1.4.5 ;;
      install) test "$2" = --frozen-lockfile ;;
      scripts/forgeRun.ts)
        test -d ../active || exit 31
        printf '{"part":"%s"}' "$2" >"$3"
        echo 'ordinary worker log'
        ;;
      *) exit 1 ;;
    esac"#,
        ),
    ] {
        let file = bin.join(name);
        fs::write(&file, format!("#!/bin/sh\nset -eu\n{script}\n")).unwrap();
        fs::set_permissions(file, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let shell = include_str!("../src/remote.sh").replace(
        "https://github.com/rust-js-lang/rust-js.git",
        &format!("file://{}", f.0.display()),
    );
    let run = |args: &[&str]| {
        let mut child = Command::new("sh")
            .args(["-s", "--"])
            .args(args)
            .env("HOME", &home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(shell.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    };
    let probe = run(&["probe", "123"]);
    assert!(probe.status.success(), "{probe:?}");
    assert!(!store.exists());
    let info: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
    let machine = info["machine"].as_str().unwrap();
    let commit = f.head();
    assert!(
        !run(&["run", "123", &commit, "1/1", "other"])
            .status
            .success()
    );
    assert!(!store.exists());
    for _ in 0..2 {
        let result = run(&["run", "123", &commit, "1/1", machine]);
        assert!(result.status.success(), "{result:?}");
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap(),
            serde_json::json!({"part":"1/1","commit":commit,"machine":machine,"run":"123"})
        );
        assert!(!store.join("active").exists());
    }
    fs::create_dir(store.join("active")).unwrap();
    assert!(!run(&["probe", "123"]).status.success());
    fs::remove_dir(store.join("active")).unwrap();
    fs::write(store.join("source/test/corpus/a.rs"), "edited").unwrap();
    assert!(!run(&["probe", "123"]).status.success());
    assert!(
        !run(&["run", "123", &commit, "1/1", machine])
            .status
            .success()
    );
    assert!(!store.join("active").exists());
}
