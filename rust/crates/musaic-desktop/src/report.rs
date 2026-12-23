//! Selftest report: JSON lines a test harness reads to follow the boot
//! (`--selftest-report FILE`, dev runs only). Disabled in normal runs.

use std::collections::HashSet;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

/// Why a benchmark sample was not kept.
#[derive(Debug)]
pub enum SampleError {
    Malformed(String),
    Write(std::io::Error),
}

#[derive(Clone, Default)]
pub struct Report(Option<Arc<Inner>>);

struct Inner {
    path: PathBuf,
    lock: Mutex<HashSet<String>>,
}

impl Report {
    pub fn new(path: Option<PathBuf>) -> Self {
        Report(path.map(|path| {
            Arc::new(Inner {
                path,
                lock: Mutex::new(HashSet::new()),
            })
        }))
    }

    pub fn enabled(&self) -> bool {
        self.0.is_some()
    }

    pub fn event(&self, name: &str, data: serde_json::Value) {
        // Bookkeeping must not disturb the run it reports on.
        let _ = self.append(name, data);
    }

    /// One sample of the Library benchmark (`bench-sample`, scripts/bench):
    /// a JSON object, kept as a `bench-sample` event. `event` and `ts` are
    /// the report's own, whatever the body says. A disabled report keeps
    /// nothing.
    pub fn bench_sample(&self, body: &[u8]) -> Result<(), SampleError> {
        let data: serde_json::Value =
            serde_json::from_slice(body).map_err(|e| SampleError::Malformed(e.to_string()))?;
        if !data.is_object() {
            return Err(SampleError::Malformed(
                "the sample is not a JSON object".into(),
            ));
        }
        self.append("bench-sample", data)
            .map_err(SampleError::Write)
    }

    fn append(&self, name: &str, mut data: serde_json::Value) -> std::io::Result<()> {
        let Some(inner) = &self.0 else { return Ok(()) };
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);
        if let Some(o) = data.as_object_mut() {
            o.insert("event".into(), name.into());
            o.insert("ts".into(), ts.into());
        }
        let _g = inner.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&inner.path)?;
        writeln!(f, "{data}")
    }

    /// First authenticated request per (method, path).
    pub fn seen(&self, method: &str, path: &str) {
        let Some(inner) = &self.0 else { return };
        let key = format!("{method} {path}");
        let first = inner
            .lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key);
        if first {
            self.event(
                "request",
                serde_json::json!({"method": method, "path": path}),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(path: &std::path::Path) -> Vec<serde_json::Value> {
        std::fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    fn report() -> (tempfile::TempDir, PathBuf, Report) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("report.jsonl");
        let report = Report::new(Some(path.clone()));
        (dir, path, report)
    }

    #[test]
    fn an_accepted_sample_appends_one_line() {
        let (_dir, path, report) = report();
        report
            .bench_sample(br#"{"measure":"peak_links","value":35}"#)
            .unwrap();
        let got = lines(&path);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0]["event"], "bench-sample");
        assert!(got[0]["ts"].is_number());
        assert_eq!(got[0]["measure"], "peak_links");
        assert_eq!(got[0]["value"], 35);
    }

    #[test]
    fn anything_but_an_object_is_refused_and_writes_nothing() {
        let (_dir, path, report) = report();
        for body in [&b"[1]"[..], b"3", b"\"x\"", b"{\"a\":", b""] {
            assert!(
                matches!(report.bench_sample(body), Err(SampleError::Malformed(_))),
                "{body:?}"
            );
        }
        assert!(lines(&path).is_empty());
    }

    #[test]
    fn a_sample_cannot_pose_as_another_event() {
        let (_dir, path, report) = report();
        report.bench_sample(br#"{"event":"exit","ts":1}"#).unwrap();
        let got = lines(&path);
        assert_eq!(got[0]["event"], "bench-sample");
        assert!(got[0]["ts"].as_f64().unwrap() > 1.0);
    }

    #[test]
    fn a_report_that_cannot_be_written_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        // A directory where the file should be: no user can append to it.
        let report = Report::new(Some(dir.path().to_path_buf()));
        assert!(matches!(
            report.bench_sample(b"{}"),
            Err(SampleError::Write(_))
        ));
    }

    #[test]
    fn a_disabled_report_writes_nothing() {
        Report::new(None).bench_sample(b"{}").unwrap();
    }
}
