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
