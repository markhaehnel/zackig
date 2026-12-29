use serde::Serialize;

#[derive(Clone, Serialize)]
pub struct Run {
    pub pid: u32,
    pub sha256: String,
    pub backend: String,
    pub startup_ms: f64,
    pub first_edit_ms: Option<f64>,
    pub edits_ms: Vec<f64>,
    pub shows_ms: Vec<f64>,
    pub focus_checks: usize,
    pub typing_cpu: f64,
    pub visible: Idle,
    pub hidden: Idle,
}
#[derive(Clone, Copy, Serialize)]
pub struct Idle {
    pub cpu: f64,
    pub memory: Memory,
}
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Memory {
    Footprint(u64),
    Windows {
        private_bytes: u64,
        working_set_bytes: u64,
    },
}

#[derive(Serialize)]
pub struct Stats {
    count: usize,
    median: f64,
    p95: f64,
}
#[derive(Debug)]
pub struct InvalidRun;

fn stats(values: impl Iterator<Item = f64>) -> Result<Stats, InvalidRun> {
    let mut values = values.collect::<Vec<_>>();
    let count = values.len();
    if count == 0 || values.iter().any(|v| !v.is_finite() || *v < 0.) {
        return Err(InvalidRun);
    }
    values.sort_by(f64::total_cmp);
    Ok(Stats {
        count,
        median: (values[(count - 1) / 2] + values[count / 2]) / 2.,
        p95: values[(count * 95).div_ceil(100) - 1],
    })
}

#[derive(Serialize)]
pub struct Report {
    startup_ms: Stats,
    first_edit_ms: Stats,
    edits_ms: Stats,
    shows_ms: Stats,
    typing_cpu: Stats,
    visible_cpu: Stats,
    hidden_cpu: Stats,
    visible: MemoryStats,
    hidden: MemoryStats,
}
#[derive(Serialize)]
#[serde(untagged)]
enum MemoryStats {
    Mac {
        footprint_bytes: Stats,
    },
    Windows {
        private_bytes: Stats,
        working_set_bytes: Stats,
    },
}

pub fn summarize(runs: &[Run]) -> Result<Report, InvalidRun> {
    if runs.len() != 3 {
        return Err(InvalidRun);
    }
    let first = &runs[0];
    let mac = first.backend == "Metal";
    if (!mac
        && !first
            .backend
            .strip_prefix("D3D11 ")
            .is_some_and(|gpu| !gpu.trim().is_empty()))
        || first.sha256.len() != 64
        || !first.sha256.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(InvalidRun);
    }
    for (i, r) in runs.iter().enumerate() {
        if r.pid == 0
            || runs[..i].iter().any(|other| other.pid == r.pid)
            || r.sha256 != first.sha256
            || r.backend != first.backend
            || r.first_edit_ms.is_none()
            || r.edits_ms.len() != 120
            || r.shows_ms.len() != 15
            || r.focus_checks != 38
        {
            return Err(InvalidRun);
        }
    }
    let memory = |pick: fn(&Run) -> Idle| {
        let mut bytes = Vec::new();
        let mut working = Vec::new();
        for r in runs {
            match pick(r).memory {
                Memory::Footprint(n) if mac && n > 0 => bytes.push(n as f64),
                Memory::Windows {
                    private_bytes,
                    working_set_bytes,
                } if !mac && private_bytes > 0 && working_set_bytes > 0 => {
                    bytes.push(private_bytes as f64);
                    working.push(working_set_bytes as f64);
                }
                _ => return Err(InvalidRun),
            }
        }
        let bytes = stats(bytes.into_iter())?;
        if mac {
            Ok(MemoryStats::Mac {
                footprint_bytes: bytes,
            })
        } else {
            Ok(MemoryStats::Windows {
                private_bytes: bytes,
                working_set_bytes: stats(working.into_iter())?,
            })
        }
    };
    Ok(Report {
        startup_ms: stats(runs.iter().map(|r| r.startup_ms))?,
        first_edit_ms: stats(runs.iter().filter_map(|r| r.first_edit_ms))?,
        edits_ms: stats(runs.iter().flat_map(|r| r.edits_ms.iter().copied()))?,
        shows_ms: stats(runs.iter().flat_map(|r| r.shows_ms.iter().copied()))?,
        typing_cpu: stats(runs.iter().map(|r| r.typing_cpu))?,
        visible_cpu: stats(runs.iter().map(|r| r.visible.cpu))?,
        hidden_cpu: stats(runs.iter().map(|r| r.hidden.cpu))?,
        visible: memory(|r| r.visible)?,
        hidden: memory(|r| r.hidden)?,
    })
}

#[test]
fn reject_partial_run() {
    let runs = (1..=3)
        .map(|pid| Run {
            pid,
            sha256: "a".repeat(64),
            backend: "Metal".into(),
            startup_ms: 10.,
            first_edit_ms: Some(0.5),
            edits_ms: vec![0.5; 120],
            shows_ms: vec![1.; 15],
            focus_checks: 38,
            typing_cpu: 5.,
            visible: Idle {
                cpu: 1.,
                memory: Memory::Footprint(1024),
            },
            hidden: Idle {
                cpu: 0.,
                memory: Memory::Footprint(512),
            },
        })
        .collect::<Vec<_>>();
    let report = summarize(&runs).unwrap();
    assert_eq!(report.shows_ms.count, 45);
    assert_eq!(report.edits_ms.count, 360);
    let mut windows = runs.clone();
    for r in &mut windows {
        r.backend = "D3D11 test".into();
        r.hidden.memory = Memory::Windows {
            private_bytes: 1000,
            working_set_bytes: 4000,
        };
        r.visible.memory = Memory::Windows {
            private_bytes: 2000,
            working_set_bytes: 6000,
        };
    }
    let report = serde_json::to_value(summarize(&windows).unwrap()).unwrap();
    assert_eq!(report["visible"]["working_set_bytes"]["median"], 6000.);
    assert_eq!(report["hidden"]["private_bytes"]["median"], 1000.);
    windows[1].visible.memory = Memory::Footprint(1024);
    assert!(summarize(&windows).is_err());
    let mut missed_first_edit = runs.clone();
    missed_first_edit[1].first_edit_ms = None;
    assert!(summarize(&missed_first_edit).is_err());
    assert!(summarize(&runs[..2]).is_err());
    for corrupt in [
        |r: &mut Run| {
            r.edits_ms.pop();
        },
        |r: &mut Run| {
            r.shows_ms.pop();
        },
        |r: &mut Run| r.focus_checks -= 1,
        |r: &mut Run| r.sha256 = "b".repeat(64),
        |r: &mut Run| r.backend = "D3D11".into(),
        |r: &mut Run| r.pid = 1,
        |r: &mut Run| r.visible.cpu = f64::NAN,
    ] {
        let mut partial = runs.clone();
        corrupt(&mut partial[2]);
        assert!(summarize(&partial).is_err());
    }
}

#[test]
fn nearest_rank() {
    let values = stats((1..=20).rev().map(f64::from)).unwrap();
    assert_eq!(values.median, 10.5);
    assert_eq!(values.p95, 19.);
}
