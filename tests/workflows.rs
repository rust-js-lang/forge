// Safety invariants for the two independent queues. GitHub validates the
// complete workflow syntax on upload.
#[test]
fn public_workflows_preserve_active_work_and_use_standard_workers() {
    let fast = include_str!("../.github/workflows/checks.yml");
    let full = include_str!("../.github/workflows/forge.yml");
    for file in [fast, full] {
        assert!(file.contains("concurrency:\n  group:"));
        assert!(file.contains("cancel-in-progress: false"));
        assert!(!file.contains("cancel-in-progress: true"));
        assert!(file.contains("permissions:\n  contents: read"));
        assert!(!file.contains("pull_request_target"));
        let labels: Vec<_> = file
            .lines()
            .map(str::trim)
            .filter_map(|l| l.strip_prefix("runs-on: "))
            .collect();
        assert!(!labels.is_empty() && labels.iter().all(|s| *s == "ubuntu-24.04"));
    }
    assert!(fast.contains("  pull_request:"));
    assert!(fast.contains("forge-checks-${{ github.ref }}"));
    assert!(full.contains("forge-corpus-${{ github.event_name }}-${{ github.ref }}"));
    assert!(full.contains("inputs.parts || '2'"));
    assert_eq!(
        full.matches("COUNT: ${{ needs.build.outputs.count }}")
            .count(),
        2
    );
    assert!(full.contains("fail-fast: false"));
    assert!(!full.contains("pull_request:"));
}

#[test]
fn shared_compiler_key_tracks_rust_js_inputs_and_outcomes_are_per_shard() {
    let full = include_str!("../.github/workflows/forge.yml");
    for input in [
        "src",
        "crates",
        "std/manifest.json",
        "std/compiled-std.json",
        "rust-toolchain.toml",
        "build.rs",
        "rustc-rpath.rs",
        "Cargo.toml",
        "Cargo.lock",
        ".cargo",
        "vendor",
    ] {
        assert!(full.split_whitespace().any(|s| s == input), "{input}");
    }
    assert!(full.contains("runner.arch }}-${{ steps.plan.outputs.compiler_key }}"));
    assert!(full.contains("matrix.part }}-of-${{ needs.build.outputs.count }}-"));
    let before = full.find("scripts/saved-outcomes.ts unpack").unwrap();
    let run = full.find("forge worker source").unwrap();
    let after = full.find("scripts/saved-outcomes.ts pack").unwrap();
    assert!(before < run && run < after);
}

#[test]
fn inventory_reuses_the_first_workers_toolchain_and_exact_hits_skip_packing() {
    let full = include_str!("../.github/workflows/forge.yml");
    let setup = full.find("rustup show && bun install").unwrap();
    let inventory = full.find("forge inventory source").unwrap();
    assert_eq!(full.matches("forge inventory source").count(), 1);
    assert!(setup < inventory && inventory < full.find("forge worker source").unwrap());
    assert!(
        full.contains("if: matrix.part == 1\n        run: target/debug/forge inventory source")
    );
    assert!(full.contains("id: outcomes\n        uses: actions/cache@"));
    assert!(full.contains("steps.outcomes.outputs.cache-hit != 'true'\n        run: bun scripts/saved-outcomes.ts pack"));
}
