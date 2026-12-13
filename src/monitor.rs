use super::{Result, git};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

fn runs(root: &Path) -> PathBuf {
    root.join("target/forge/runs")
}
fn save(path: &Path, data: &Value) -> Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, serde_json::to_vec(data)?)?;
    fs::rename(tmp, path)?;
    Ok(())
}

pub fn track(
    root: &Path,
    mode: &str,
    work: impl FnOnce(&Path, &mut Value) -> Result<()>,
) -> Result<()> {
    if !root.is_dir() {
        return Err("expected an existing checkout".into());
    }
    let start = Instant::now();
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?;
    let id = format!("{}-{}", now.as_nanos(), std::process::id());
    let dir = runs(root);
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{id}.json"));
    let profile = dir.canonicalize()?.join(format!("{id}.profile"));
    let mut row = json!({"schema":1,"id":id,"command":mode,"started_ms":now.as_millis(),"pid":std::process::id(),"commit":git(root,&["rev-parse","HEAD"]).ok(),"status":"running"});
    save(&path, &row)?;
    let result = work(&profile, &mut row);
    row["seconds"] = start.elapsed().as_secs_f64().into();
    if row["status"] == "running" {
        row["status"] = if result.is_ok() { "passed" } else { "failed" }.into();
    }
    if let Ok(bytes) = fs::read(&profile) {
        if let Ok(p) = serde_json::from_slice(&bytes) {
            row["profile"] = p;
        }
        let _ = fs::remove_file(profile);
    }
    row["totals"] = totals(&row);
    let summary = render(&row);
    if mode.starts_with("task/") {
        fs::create_dir_all(&dir)?;
        save(&path, &row)?;
        crate::progress::summary(mode, summary);
        return result;
    }
    let _ = std::io::stderr().write_all(summary.as_bytes());
    if let Some(file) = std::env::var_os("GITHUB_STEP_SUMMARY")
        && let Ok(mut out) = fs::OpenOptions::new().append(true).open(file)
    {
        let _ = writeln!(
            out,
            "### Forge {mode}\n\n    {}",
            summary.trim().replace('\n', "\n    ")
        );
    }
    if let Err(e) = save(&path, &row) {
        eprintln!("Forge report unavailable: {e}");
    }
    result
}

pub fn build(root: &Path, args: &[String], row: &mut Value) -> Result<()> {
    if args
        .iter()
        .any(|x| x.starts_with("--message-format") || x == "--help" || x == "-h")
    {
        return Err("Forge build owns the Cargo event stream".into());
    }
    let mut cmd = Command::new("cargo");
    cmd.current_dir(root).args([
        "build",
        "--locked",
        "--message-format=json-render-diagnostics",
    ]);
    if !args.iter().any(|x| x.starts_with("--timings")) {
        cmd.arg("--timings");
    }
    let mut child = cmd.args(args).stdout(Stdio::piped()).spawn()?;
    let mut artifacts = Vec::new();
    let mut fresh = 0;
    let start = Instant::now();
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let line = line?;
        if let Ok(event) = serde_json::from_str::<Value>(&line) {
            if event["reason"] == "compiler-artifact" {
                let reused = event["fresh"] == true;
                fresh += usize::from(reused);
                artifacts.push(json!({"target":event["target"]["name"],"kind":event["target"]["kind"],"fresh":reused,"completed":start.elapsed().as_secs_f64()}));
            }
        } else {
            println!("{line}")
        }
    }
    let status = child.wait()?;
    row["profile"] = json!({"build":start.elapsed().as_secs_f64(),"artifacts":artifacts.len(),"fresh":fresh,"outputs":artifacts});
    if !status.success() {
        return Err(format!("build failed: {status}").into());
    }
    Ok(())
}

fn items(x: &Value) -> &[Value] {
    x.as_array().map_or(&[], Vec::as_slice)
}
fn n(v: &Value) -> u64 {
    v.as_u64().unwrap_or(0)
}
fn number(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.)
}
fn label(v: &Value) -> &str {
    v.as_str().unwrap_or("?")
}
fn header(row: &Value) -> String {
    let elapsed = if let Some(s) = row["seconds"].as_f64() {
        format!("{s:.3}s")
    } else {
        let age = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
            .saturating_sub(n(&row["started_ms"]) as u128);
        format!(
            "open {:.1}s, PID {} (may have been interrupted)",
            age as f64 / 1000.,
            row["pid"]
        )
    };
    format!(
        "{}  {}  {}{}  {}  {}",
        label(&row["id"]),
        label(&row["command"]),
        label(&row["status"]),
        if row["provisional"] == true {
            " (provisional)"
        } else {
            ""
        },
        elapsed,
        label(&row["commit"]).chars().take(12).collect::<String>()
    )
}

fn participants(row: &Value) -> &[Value] {
    let workers = items(&row["workers"]);
    if workers.is_empty() {
        std::slice::from_ref(row)
    } else {
        workers
    }
}

// Wall time belongs to the coordinator. Aggregate only additive quantities.
fn totals(row: &Value) -> Value {
    let mut totals = Value::Null;
    let mut passed = 0u64;
    let mut failed = 0u64;
    let mut skipped = 0u64;
    let mut missing = 0;
    let mut jobs = 0;
    let mut verified = 0;
    for worker in participants(row) {
        if let Some(cases) = worker["times"].as_object() {
            verified += cases.len();
        } else if let Some(count) = worker["profile"]["verified"].as_u64() {
            verified += count as usize;
        }
        for span in items(&worker["profile"]["spans"])
            .iter()
            .filter(|s| s["bun"] == true)
        {
            jobs += 1;
            let c = &span["counts"];
            if let (Some(p), Some(f), Some(s)) = (
                c["passed"].as_u64(),
                c["failed"].as_u64(),
                c["skipped"].as_u64(),
            ) {
                passed = passed.saturating_add(p);
                failed = failed.saturating_add(f);
                skipped = skipped.saturating_add(s);
            } else {
                missing += 1;
            }
        }
    }
    if verified > 0 {
        totals["verified_cases"] = verified.into()
    }
    if jobs > 0 && jobs == missing {
        totals["bun"] = json!({"jobs_without_counts":missing,"jobs":jobs});
    } else if jobs > 0 {
        totals["bun"] = json!({"ran":passed.saturating_add(failed),"passed":passed,"failed":failed,"skipped":skipped,"jobs_without_counts":missing,"jobs":jobs});
    }
    totals
}

fn render(row: &Value) -> String {
    use std::fmt::Write;
    let mut out = header(row) + "\n";
    if row["command"] == "ci" {
        let _ = writeln!(out, "{}  {}", label(&row["url"]), row["states"]);
        out.push_str("Completed job spans only. Bun counts cover the test shards.\n");
    }
    let workers = items(&row["workers"]);
    let rows = participants(row);
    let mut cases = Vec::new();
    let mut jobs = Vec::new();
    for w in rows {
        let p = &w["profile"];
        let who = w["host"]
            .as_str()
            .or_else(|| w["part"].as_str())
            .unwrap_or("local");
        if let Some(times) = w["times"].as_object() {
            let _ = write!(out, "{who}  {} verified cases", times.len());
            if let Some(all) = p["available"].as_u64() {
                let _ = write!(out, " / {} assigned / {all} available", p["selected"]);
            }
            out.push('\n');
            cases.extend(
                times
                    .iter()
                    .map(|(name, time)| (number(time), name.as_str())),
            );
        }
        if p.is_null() {
            continue;
        }
        for key in ["lease", "build", "tests", "stores", "compiles"] {
            if let Some(seconds) = p[key].as_f64() {
                let _ = write!(out, "{key} {seconds:.3}s  ");
            }
        }
        out.push('\n');
        if let Some(artifacts) = p["artifacts"].as_u64() {
            let fresh = n(&p["fresh"]);
            if p["shared"] == true {
                out.push_str("Shared compiler verified\n");
            } else {
                let _ = writeln!(
                    out,
                    "Cargo  {artifacts} artifacts, {} built, {fresh} fresh",
                    artifacts.saturating_sub(fresh)
                );
            }
        }
        if p["jobs"].is_number() {
            let _ = writeln!(
                out,
                "{} jobs reported / {} planned, {} corpus cases selected of {}",
                items(&p["spans"]).len(),
                p["jobs"],
                p["selected"],
                p["available"]
            );
        }
        if p["verified"].is_number() {
            let _ = writeln!(out, "{} verified corpus cases", p["verified"]);
        }
        let c = &p["cache"];
        if c.is_object() {
            let _ = writeln!(
                out,
                "JS compile cache  {} hits, {} misses, {} bypasses, {} damaged",
                c["hit"], c["miss"], c["bypass"], c["damaged"]
            );
        }
        for span in items(&p["spans"]) {
            jobs.push((
                number(&span["seconds"]),
                format!("{who}/{}", label(&span["part"])),
            ));
        }
        let spans = items(&p["spans"]);
        if !spans.is_empty() {
            let busy: f64 = spans.iter().map(|s| number(&s["seconds"])).sum();
            let end = spans
                .iter()
                .map(|s| number(&s["start"]) + number(&s["seconds"]))
                .fold(0.0, f64::max);
            let locks: f64 = spans.iter().map(|s| number(&s["locked"])).sum();
            if end > 0. {
                let _ = writeln!(
                    out,
                    "{who}  {:.2} concurrent jobs on average over {end:.3}s",
                    busy / end
                );
            }
            if locks > 0. {
                let _ = writeln!(out, "Cargo lock wait  {locks:.3} job-seconds");
            }
        }
    }
    let t = totals(row);
    let bun = &t["bun"];
    if bun.is_object() && bun["ran"].is_null() {
        let _ = writeln!(
            out,
            "Bun  unknown outcomes, {} jobs without counts",
            bun["jobs_without_counts"]
        );
    } else if bun.is_object() {
        let _ = writeln!(
            out,
            "Bun  {} ran ({} passed, {} failed), {} skipped registrations, {} jobs without counts",
            bun["ran"], bun["passed"], bun["failed"], bun["skipped"], bun["jobs_without_counts"]
        );
    }
    if !workers.is_empty() {
        let _ = writeln!(
            out,
            "{} verified cases across {} workers",
            cases.len(),
            workers.len()
        );
    }
    jobs.sort_by(|a, b| b.0.total_cmp(&a.0));
    cases.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (time, name) in jobs.iter().take(5) {
        let _ = writeln!(out, "Job   {time:8.3}s  {name}");
    }
    for (time, name) in cases.iter().take(5) {
        let _ = writeln!(out, "Case  {time:8.3}s  {name}");
    }
    out
}

fn trace(row: &Value) -> Value {
    let mut events = vec![];
    for (i, w) in participants(row).iter().enumerate() {
        let who = w["host"]
            .as_str()
            .or_else(|| w["part"].as_str())
            .unwrap_or("local");
        events.push(json!({"ph":"M","name":"process_name","pid":i+1,"tid":0,"args":{"name":who}}));
        for (lane, s) in items(&w["profile"]["spans"]).iter().enumerate() {
            events.push(json!({"name":s["part"],"ph":"X","pid":i+1,"tid":lane+1,"ts":number(&s["start"])*1e6,"dur":number(&s["seconds"])*1e6,"args":s}));
        }
        for a in items(&w["profile"]["outputs"]) {
            events.push(json!({"name":a["target"],"ph":"i","s":"t","pid":i+1,"tid":1,"ts":number(&a["completed"])*1e6,"args":a}));
        }
    }
    json!({"traceEvents":events})
}

pub fn inspect(root: &Path, cmd: &str, args: &[String]) -> Result<()> {
    let dir = runs(root);
    let mut paths = vec![];
    if dir.exists() {
        for e in fs::read_dir(&dir)? {
            let file = e?.path();
            if file.extension().is_some_and(|e| e == "json") {
                paths.push(file);
            }
        }
    }
    paths.sort_unstable();
    let get = |id: &str| -> Result<Value> {
        let path = if id == "latest" {
            paths.last()
        } else {
            paths
                .iter()
                .find(|p| p.file_stem().is_some_and(|s| s == id))
        }
        .ok_or("unknown run, see forge history ROOT")?;
        Ok(serde_json::from_slice(&fs::read(path)?)?)
    };
    match (cmd, args) {
        ("dashboard", []) => {
            let mut data = vec![];
            for p in paths.iter().rev().take(30) {
                if let Ok(mut row) = serde_json::from_slice::<Value>(&fs::read(p)?)
                    && row["schema"] == 1
                {
                    row["totals"] = totals(&row);
                    data.push(row);
                }
            }
            if data.is_empty() {
                return Err("no run records for dashboard".into());
            }
            // Escape script terminators even though the payload is inert JSON.
            let json = serde_json::to_string(&data)?.replace('<', "\\u003c");
            let html = include_str!("dashboard.html").replace("__FORGE_RUNS__", &json);
            let file = root.join("target/forge/dashboard.html");
            fs::write(&file, html)?;
            println!("{}", file.canonicalize()?.display());
        }
        ("history", []) => {
            for p in paths.iter().rev().take(30) {
                if let Ok(row) = serde_json::from_slice(&fs::read(p)?) {
                    println!("{}", header(&row))
                }
            }
        }
        ("compare", [a, b]) => {
            let (old, new) = (get(a)?, get(b)?);
            if old["command"] != new["command"]
                || old["manifest"] != new["manifest"]
                || old["schedule"] != new["schedule"]
                || old["provisional"] != new["provisional"]
                || old["status"] != "passed"
                || new["status"] != "passed"
            {
                return Err("compare two passed runs of the same command".into());
            }
            if old["times"]
                .as_object()
                .map(|m| m.keys().collect::<Vec<_>>())
                != new["times"]
                    .as_object()
                    .map(|m| m.keys().collect::<Vec<_>>())
            {
                return Err("different corpus selections".into());
            }
            println!("{}\n{}", header(&old), header(&new));
            for key in ["seconds", "lease", "build", "tests", "stores", "compiles"] {
                let value = |r: &Value| {
                    if key == "seconds" {
                        r[key].as_f64()
                    } else {
                        r["profile"][key].as_f64()
                    }
                };
                if let (Some(x), Some(y)) = (value(&old), value(&new)) {
                    println!("{key:10} {x:.3}s -> {y:.3}s  {:+.3}s", y - x);
                }
            }
            if let Some(times) = new["times"].as_object() {
                let mut deltas = times
                    .iter()
                    .map(|(name, time)| (number(time) - number(&old["times"][name]), name))
                    .collect::<Vec<_>>();
                deltas.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
                for (delta, name) in deltas.iter().take(10) {
                    println!("{delta:+.3}s  {name}");
                }
            }
        }
        ("report" | "trace" | "json", []) | ("report" | "trace" | "json", [_]) => {
            let row = get(args.first().map_or("latest", String::as_str))?;
            match cmd {
                "trace" => println!("{}", trace(&row)),
                "json" => println!("{row}"),
                _ => print!("{}", render(&row)),
            }
        }
        _ => return Err(super::USAGE.into()),
    }
    Ok(())
}

// The upstream runner also creates these directories when invoked without
// Forge. A closed XML file is a progress signal only. It may describe failures.
pub fn status(root: &Path) -> Result<()> {
    let base = root.join("target/forge");
    let mut open = 0;
    if runs(root).exists() {
        for file in fs::read_dir(runs(root))?.flatten() {
            if file.path().extension().is_some_and(|s| s == "json")
                && let Ok(data) = fs::read(file.path())
                && let Ok(row) = serde_json::from_slice::<Value>(&data)
                && row["status"] == "running"
            {
                println!("{}", header(&row));
                open += 1;
            }
        }
    }
    if base.exists() {
        for dir in fs::read_dir(base)?.flatten() {
            if !dir.file_name().to_string_lossy().starts_with("run-") {
                continue;
            }
            let Ok(files) = fs::read_dir(dir.path()) else {
                continue;
            };
            let (mut cases, mut parts, mut closed) = (0, 0, 0);
            for file in files.flatten() {
                let name = file.file_name();
                let name = name.to_string_lossy();
                if name.parse::<usize>().is_ok() {
                    if let Ok(text) = fs::read_to_string(file.path()) {
                        cases += text.lines().count();
                        parts += 1;
                    }
                } else if name.ends_with(".xml")
                    && fs::read_to_string(file.path())
                        .is_ok_and(|s| s.trim_end().ends_with("</testsuites>"))
                {
                    closed += 1;
                }
            }
            println!(
                "{}  {cases} cases assigned, {closed}/{parts} reports closed (unverified)",
                dir.file_name().to_string_lossy()
            );
            open += 1;
        }
    }
    if open == 0 {
        println!("No open Forge records or pending corpus directories");
    }
    Ok(())
}

pub fn ci(root: &Path, args: &[String]) -> Result<()> {
    if let Some(id) = args.first() {
        super::number(id, usize::MAX)?;
    }
    let output = Command::new("bun")
        .current_dir(root)
        .args(["-e", include_str!("ci.js")])
        .args(args)
        .stderr(Stdio::inherit())
        .output()?;
    if !output.status.success() {
        return Err("could not read Rust.js CI".into());
    }
    let mut row: Value = serde_json::from_slice(&output.stdout)?;
    row["totals"] = totals(&row);
    print!("{}", render(&row));
    let id = label(&row["id"]);
    if !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err("invalid CI identity".into());
    }
    if matches!(
        label(&row["status"]),
        "passed" | "failed" | "cancelled" | "timed_out"
    ) {
        let dir = runs(root);
        fs::create_dir_all(&dir)?;
        save(&dir.join(format!("{id}.json")), &row)?;
    }
    Ok(())
}
