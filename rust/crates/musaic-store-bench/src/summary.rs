//! `summary`: medians and spread of the raw samples. No verdict and no
//! threshold is applied here.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;

use serde_json::Value;

use crate::{Result, scratch, text};

/// The `p`th percentile (0 to 100), interpolated between the two nearest
/// ranks.
pub fn percentile(values: &[f64], p: f64) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let Some(last) = sorted.len().checked_sub(1) else {
        return f64::NAN;
    };
    let at = p / 100.0 * last as f64;
    let low = sorted[at.floor() as usize];
    let high = sorted[at.ceil() as usize];
    low + (high - low) * at.fract()
}

fn lines(path: &Path) -> Result<Vec<Value>> {
    match std::fs::read_to_string(path) {
        Ok(data) => data
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str(l).map_err(text))
            .collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn median_of(rows: &[&Value], key: &str) -> Option<f64> {
    let values: Vec<f64> = rows.iter().filter_map(|r| r[key].as_f64()).collect();
    (!values.is_empty()).then(|| percentile(&values, 50.0))
}

fn whole(value: Option<f64>) -> String {
    value.map_or_else(|| "-".to_owned(), |v| format!("{v:.0}"))
}

fn tenth(value: Option<f64>) -> String {
    value.map_or_else(|| "-".to_owned(), |v| format!("{v:.1}"))
}

/// The summary and build tables of the samples, builds and sizes.
pub fn render(samples: &[Value], builds: &[Value], sizes: &Value, failed: &[String]) -> String {
    let mut out = String::from(
        "# Store measurement\n\n## Workloads\n\n\
         | workload | store | cache | setting | connection | runs | median ms | p10 ms | p90 ms | peak RSS KiB | file bytes |\n\
         |---|---|---|---|---|---|---|---|---|---|---|\n",
    );
    let mut groups: BTreeMap<[String; 5], Vec<&Value>> = BTreeMap::new();
    for sample in samples {
        let field = |k: &str| sample[k].as_str().unwrap_or("-").to_owned();
        let key = [
            field("workload"),
            field("store"),
            field("cache"),
            field("cache_setting"),
            field("connection"),
        ];
        groups.entry(key).or_default().push(sample);
    }
    for (key, rows) in &groups {
        let millis: Vec<f64> = rows.iter().filter_map(|r| r["millis"].as_f64()).collect();
        let [workload, store, cache, setting, connection] = key;
        let _ = writeln!(
            out,
            "| {workload} | {store} | {cache} | {setting} | {connection} | {} | {:.2} | {:.2} | {:.2} | {} | {} |",
            millis.len(),
            percentile(&millis, 50.0),
            percentile(&millis, 10.0),
            percentile(&millis, 90.0),
            whole(median_of(rows, "rss_peak_kib")),
            whole(median_of(rows, "file_bytes")),
        );
    }
    for name in failed {
        let _ = writeln!(out, "\n`{name}` failed and has no number.");
    }
    if let Some(map) = sizes.as_object() {
        out.push_str(
            "\n## File size of the catalog\n\n| store | as built | compacted |\n|---|---|---|\n",
        );
        for (store, size) in map {
            let _ = writeln!(
                out,
                "| {store} | {} | {} |",
                size["file_bytes"], size["file_bytes_compacted"]
            );
        }
    }
    build_table(&mut out, builds);
    out
}

fn build_table(out: &mut String, builds: &[Value]) {
    if builds.is_empty() {
        return;
    }
    let mut groups: BTreeMap<(String, String), Vec<&Value>> = BTreeMap::new();
    for build in builds {
        let field = |k: &str| build[k].as_str().unwrap_or("-").to_owned();
        groups
            .entry((field("target"), field("store")))
            .or_default()
            .push(build);
    }
    out.push_str(
        "\n## Builds (release)\n\n\
         | target | store | runs | clean s | incremental s | stripped binary bytes | dependencies |\n\
         |---|---|---|---|---|---|---|\n",
    );
    for ((target, store), rows) in &groups {
        let _ = writeln!(
            out,
            "| {target} | {store} | {} | {} | {} | {} | {} |",
            rows.len(),
            tenth(median_of(rows, "clean_build_s")),
            tenth(median_of(rows, "incremental_build_s")),
            whole(median_of(rows, "binary_bytes")),
            whole(median_of(rows, "dependency_count")),
        );
    }
    let of = |target: &str, store: &str, key: &str| {
        groups
            .get(&(target.to_owned(), store.to_owned()))
            .and_then(|rows| median_of(rows, key))
    };
    let estimate = |key: &str| {
        Some(
            of("app", "sqlite", key)? - of("minimal-binary", "sqlite", key)?
                + of("minimal-binary", "redb", key)?,
        )
    };
    if let Some(size) = estimate("binary_bytes") {
        let _ = writeln!(
            out,
            "| app-estimated | redb | - | {} | {} | {size:.0} | - |",
            tenth(estimate("clean_build_s")),
            tenth(estimate("incremental_build_s")),
        );
        out.push_str(
            "\n`app-estimated` is not a build: it is the app with SQLite, less the minimal SQLite \
             program's figure, plus the minimal redb program's.\n",
        );
    }
}

/// Write `summary.md` from what the work folder holds.
pub fn summary(work: &Path) -> Result<()> {
    let work = scratch::open(work)?;
    let samples = lines(&work.join("samples.jsonl"))?;
    let builds = lines(&work.join("builds.jsonl"))?;
    let read = |name: &str| crate::prepare::read_json(&work.join(name)).unwrap_or(Value::Null);
    let failed: Vec<String> = read("failed.json")
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let out = render(&samples, &builds, &read("sizes.json"), &failed);
    std::fs::write(work.join("summary.md"), out).map_err(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn percentiles_of_known_numbers() {
        let odd = [5.0, 1.0, 3.0, 2.0, 4.0];
        assert_eq!(percentile(&odd, 50.0), 3.0);
        assert!((percentile(&odd, 10.0) - 1.4).abs() < 1e-9);
        assert!((percentile(&odd, 90.0) - 4.6).abs() < 1e-9);
        let even = [4.0, 1.0, 3.0, 2.0];
        assert_eq!(percentile(&even, 50.0), 2.5);
        assert_eq!(percentile(&[7.0], 90.0), 7.0);
        assert!(percentile(&[], 50.0).is_nan());
    }

    #[test]
    fn a_failed_workload_is_named_and_has_no_row() {
        let sample = |ms: f64| {
            json!({"workload": "open", "store": "sqlite", "cache": "warm",
                   "cache_setting": "default", "connection": "per_op", "millis": ms,
                   "rss_peak_kib": null, "file_bytes": 10})
        };
        let out = render(
            &[sample(1.0), sample(3.0)],
            &[],
            &Value::Null,
            &["findings_list".to_owned()],
        );
        assert!(
            out.contains(
                "| open | sqlite | warm | default | per_op | 2 | 2.00 | 1.20 | 2.80 | - | 10 |"
            ),
            "{out}"
        );
        assert!(out.contains("`findings_list` failed and has no number."));
        assert!(!out.contains("| findings_list |"));
    }
}
