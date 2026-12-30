//! Interactive release harness. Keep GPUI children on the native main thread.
#[path = "support/metrics.rs"]
mod metrics;
#[allow(dead_code)]
mod support;
use metrics::*;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs, thread,
    time::{Duration, Instant},
};
use support::{FRONT, HIDDEN, Key::*, Probe, native};

fn main() {
    support::driver(|| {
        if std::env::args().any(|arg| arg == "measure") {
            if cfg!(debug_assertions) {
                panic!("Use --release");
            } else {
                measure();
            }
        }
    });
}

fn measure() {
    #[cfg(target_os = "macos")]
    native::preflight();
    let mut runs = Vec::new();
    for trial in 1..=3 {
        let mut stage = "startup";
        let mut edits = Vec::new();
        let mut shows = Vec::new();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            capture(&mut stage, &mut edits, &mut shows)
        }));
        match result {
            Ok(run) => {
                println!("{}", json!({"trial":trial,"run":run}));
                runs.push(run);
            }
            Err(error) => {
                println!(
                    "{}",
                    json!({"failed_trial":trial,"stage":stage,"edits_ms":edits,"shows_ms":shows})
                );
                std::panic::resume_unwind(error);
            }
        }
    }
    let report = summarize(&runs).expect("Invalid batch, exclude all three runs");
    println!("{}", json!({"report":report}));
}

fn elapsed(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.
}

fn capture(stage: &mut &'static str, edits: &mut Vec<f64>, shows: &mut Vec<f64>) -> Run {
    let sha256 = Sha256::digest(fs::read(std::env::current_exe().unwrap()).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("config.toml"),
        "[general]\nhotkey='Ctrl+Alt+Shift+J'\n",
    )
    .unwrap();
    let start = Instant::now();
    let mut panel = Probe::ready("resident", dir.path());
    let startup_ms = elapsed(start);
    let pid = panel.child.id();
    let mut witness = Probe::ready("a", dir.path());
    witness.send("activate");
    witness.expect(FRONT);
    panel.expect(HIDDEN);
    panel.send("monitor");
    let backend = panel.reply();

    *stage = "first activation";
    let mut focus_checks = 0;
    show(&mut panel, &mut witness, &mut focus_checks);
    *stage = "first edit";
    let start = Instant::now();
    native::key(pid, V);
    assert_eq!(panel.reply(), "edit 1");
    let first_edit_ms = Some(elapsed(start));
    let first = panel.snapshot();
    assert!(
        first.key
            && first.foreground == panel.expected_panel_foreground(&witness)
            && first.selected == Some(0)
            && first.result == "app"
    );
    native::key(pid, Backspace);
    assert_eq!(panel.reply(), "edit 2");
    panel.expect("status true true empty");
    panel.frame();
    *stage = "typing";
    let (cpu, _) = resources(&mut panel);
    let typing = Instant::now();
    for (index, key) in [
        V, I, S, U, A, L, Backspace, Backspace, Backspace, Backspace, Backspace, Backspace,
    ]
    .into_iter()
    .cycle()
    .take(120)
    .enumerate()
    {
        let start = Instant::now();
        native::key(pid, key);
        let reply = panel.reply();
        let ms = elapsed(start);
        assert_eq!(reply, format!("edit {}", index + 3));
        edits.push(ms);
        let deadline = typing + Duration::from_millis((index as u64 + 1) * 100);
        assert!(Instant::now() < deadline, "Missed typing cadence");
        thread::sleep(deadline.saturating_duration_since(Instant::now()));
    }
    let typing_cpu = percent(&mut panel, cpu, typing).cpu;
    panel.send("stop");
    assert_eq!(panel.reply(), "stopped");
    panel.expect("status true true empty");
    *stage = "visible idle";
    let visible = idle(&mut panel);
    panel.expect(FRONT);
    dismiss(&mut panel, &mut witness, &mut focus_checks);
    *stage = "hidden idle";
    let hidden = idle(&mut panel);
    panel.expect(HIDDEN);
    for index in 0..18 {
        *stage = if index < 3 { "warmup" } else { "warm show" };
        let ms = show(&mut panel, &mut witness, &mut focus_checks);
        if index >= 3 {
            shows.push(ms);
        }
        dismiss(&mut panel, &mut witness, &mut focus_checks);
    }
    *stage = "shutdown";
    panel.quit(0);
    witness.quit(0);
    dir.close().unwrap();
    Run {
        pid,
        sha256,
        backend,
        startup_ms,
        first_edit_ms,
        edits_ms: std::mem::take(edits),
        shows_ms: std::mem::take(shows),
        focus_checks,
        typing_cpu,
        visible,
        hidden,
    }
}

fn show(panel: &mut Probe, witness: &mut Probe, checks: &mut usize) -> f64 {
    witness.expect(FRONT);
    #[cfg(windows)]
    witness.grant(panel.child.id());
    let start = Instant::now();
    witness.send("toggle");
    loop {
        panel.send("status");
        if panel.reply() == "status true true empty" {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(3), "Focus timeout");
        thread::sleep(Duration::from_millis(1));
    }
    let ms = elapsed(start);
    *checks += 1;
    assert_eq!(witness.reply(), "toggled");
    ms
}

fn dismiss(panel: &mut Probe, witness: &mut Probe, checks: &mut usize) {
    native::key(panel.child.id(), Escape);
    panel.expect(HIDDEN);
    witness.expect(FRONT);
    *checks += 1;
}

fn resources(panel: &mut Probe) -> (f64, Memory) {
    panel.send("resources");
    let reply = panel.reply();
    let mut fields = reply.split_whitespace();
    let cpu = fields.next().unwrap().parse().unwrap();
    let bytes = fields.next().unwrap().parse().unwrap();
    let memory = match fields.next() {
        None => Memory::Footprint(bytes),
        Some(ws) => Memory::Windows {
            private_bytes: bytes,
            working_set_bytes: ws.parse().unwrap(),
        },
    };
    (cpu, memory)
}

fn percent(panel: &mut Probe, cpu: f64, start: Instant) -> Idle {
    let (end, memory) = resources(panel);
    Idle {
        cpu: (end - cpu) * 100. / start.elapsed().as_secs_f64(),
        memory,
    }
}

fn idle(panel: &mut Probe) -> Idle {
    let (cpu, _) = resources(panel);
    let start = Instant::now();
    thread::sleep(Duration::from_secs(5));
    percent(panel, cpu, start)
}
