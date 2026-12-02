//! `cargo xtask perf-report`: refreshes the generated half of the one performance page.
//!
//! It runs the scenario gate (`cargo xtask perf`) and the live-heap example in release, then
//! replaces what sits between `<!-- perf:gate:start -->` and `<!-- perf:gate:end -->` in
//! `docs/performance.zh-CN.md` with what the tools themselves printed, so the table on the page
//! cannot drift the way a hand-copied one does. Everything else on that page is written by hand.

use std::path::Path;
use std::process::Command;

const PAGE: &str = "docs/performance.zh-CN.md";
const START: &str = "<!-- perf:gate:start -->";
const END: &str = "<!-- perf:gate:end -->";

/// Runs `cmd` in `dir` and keeps its stdout; a failure carries the tail of its stderr.
fn capture(mut cmd: Command, dir: &Path) -> Result<String, String> {
    cmd.current_dir(dir);
    let out = cmd.output().map_err(|e| format!("run {cmd:?}: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let tail: Vec<&str> = err.lines().rev().take(6).collect();
        let tail: Vec<&str> = tail.into_iter().rev().collect();
        return Err(format!("{cmd:?} failed:\n{}", tail.join("\n")));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let mut c = Command::new("git");
    c.arg("-C").arg(root).args(args);
    Ok(capture(c, root)?.trim().to_string())
}

pub fn run(root: &Path) -> Result<(), String> {
    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).map_err(|e| format!("read Cargo.toml: {e}"))?;
    let version = crate::version::read(&manifest)?;
    let sha = git(root, &["rev-parse", "--short", "HEAD"])?;
    let date = git(root, &["log", "-1", "--format=%cs"])?;
    let mut rv = Command::new("rustc");
    rv.arg("-V");
    let rustc = capture(rv, root)?;
    let exe = std::env::current_exe().map_err(|e| format!("current exe: {e}"))?;

    eprintln!("perf-report: the scenario gate — this measures the release build and takes a few minutes");
    eprintln!("perf-report: run it on an idle machine; a build running beside it mis-measures the saves");
    let mut perf = Command::new(&exe);
    perf.args(["perf", "--repeat=3"]);
    let table = capture(perf, root)?;

    eprintln!("perf-report: the live heap at 1,000,000 x 6");
    let mut mem = Command::new("cargo");
    mem.args(["run", "--release", "-q", "-p", "cella-engine", "--example", "memory", "--", "1000000"]);
    let heap = capture(mem, root)?;
    // The heap output is long: the page keeps its headline lines, and the whole of it lands beside
    // the other raw rulers under `target/` (generated, not committed).
    let heap_head = heap.lines().filter(|l| l.contains("TOTAL") || l.contains("saved as xlsx")).collect::<Vec<_>>().join("\n");
    let raw = root.join("target/performance");
    std::fs::create_dir_all(&raw).map_err(|e| format!("create {}: {e}", raw.display()))?;
    std::fs::write(raw.join("memory.txt"), crate::eol::for_write(&raw.join("memory.txt"), &heap))
        .map_err(|e| format!("write target/performance/memory.txt: {e}"))?;

    let block = render(&version, &sha, &date, rustc.trim(), &table, &heap_head);
    let path = root.join(PAGE);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("read {PAGE}: {e}"))?;
    let (Some(start), Some(end)) = (text.find(START), text.find(END)) else {
        return Err(format!("{PAGE} must contain {START} and {END}"));
    };
    if end < start {
        return Err(format!("{PAGE}: {END} comes before {START}"));
    }
    let mut next = String::with_capacity(text.len());
    next.push_str(&text[..start + START.len()]);
    next.push('\n');
    next.push_str(&block);
    next.push('\n');
    next.push_str(&text[end..]);
    let text = crate::eol::for_write(&path, &next);
    std::fs::write(&path, text).map_err(|e| format!("write {PAGE}: {e}"))?;
    println!("perf-report: updated the gate section of {PAGE}");
    Ok(())
}

fn render(version: &str, sha: &str, date: &str, rustc: &str, table: &str, heap: &str) -> String {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    format!(
        r#"> **生成于 {date}**（`{sha}`，Cella {version}；{os} {arch}；{rustc}）。
> 机器空闲时跑，每个场景取三次中最快的一次。**一边编译一边测不算测量。**

```text
{table}
```

内存摘要（完整明细见 `target/performance/memory.txt`）：

```text
{heap}
```"#
    )
}
