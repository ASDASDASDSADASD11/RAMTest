//! Export: a run as JSON (replayable, every field) or CSV (one row per error,
//! run columns repeated), and the history list as CSV or JSON.

use crate::error::EngineError;
use crate::history::RunSummary;
use crate::report::RunReport;

/// The report as pretty JSON: the exact document the app loads to replay.
pub fn report_json(report: &RunReport) -> Result<String, EngineError> {
    serde_json::to_string_pretty(report)
        .map_err(|error| EngineError::Platform(format!("export: {error}")))
}

fn escape(field: &str) -> String {
    if field.contains(',') || field.contains('"') || field.contains('\n') || field.contains('\r') {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

/// A run as CSV. The first columns describe the run, the rest describe one
/// error per row; a run with no errors still produces one row, so the summary
/// is never lost.
pub fn report_csv(report: &RunReport) -> String {
    let mut out = String::new();
    out.push_str(
        "started_at_ms,outcome,duration_ms,memory_allocated_mib,workers,kernel,requested_isa,\
         cache_bypass,coverage_percent,errors_total,errors_truncated,throughput_avg_mbps,\
         error_index,error_number,error_timestamp_ms,error_elapsed_ms,error_worker,\
         error_algorithm,error_address,error_page,error_offset_words,expected,actual,xor\n",
    );

    let run_columns = format!(
        "{},{},{},{},{},{},{},{},{:.4},{},{},{:.2}",
        report.started_at_ms,
        escape(report.outcome.label()),
        report.duration_ms,
        report.bytes_allocated >> 20,
        report.workers,
        report.kernel.id(),
        report.requested_isa.id(),
        i32::from(report.cache_bypass),
        report.coverage_percent,
        report.errors_total,
        i32::from(report.errors_truncated),
        report.throughput_avg_mbps
    );

    if report.errors.is_empty() {
        out.push_str(&run_columns);
        out.push_str(",,,,,,,,,,,\n");
        return out;
    }

    for (position, error) in report.errors.iter().enumerate() {
        out.push_str(&run_columns);
        out.push(',');
        out.push_str(&format!(
            "{},{},{},{},{},{},{:#x},{},{},{:#018x},{:#018x},{:#018x}\n",
            position + 1,
            error.index,
            error.timestamp_ms,
            error.elapsed_ms,
            error.worker,
            error.algorithm.id(),
            error.address,
            error.page,
            error.offset_words,
            error.expected,
            error.actual,
            error.xor,
        ));
    }
    out
}

/// The history list as CSV.
pub fn history_csv(runs: &[RunSummary]) -> String {
    let mut out = String::from(
        "id,started_at_ms,profile,outcome,duration_ms,memory_allocated_mib,\
         coverage_percent,errors_total,workers,kernel\n",
    );
    for run in runs {
        out.push_str(&format!(
            "{},{},{},{},{},{},{:.4},{},{},{}\n",
            run.id,
            run.started_at_ms,
            escape(&run.profile),
            escape(run.outcome.label()),
            run.duration_ms,
            run.bytes_allocated >> 20,
            run.coverage_percent,
            run.errors_total,
            run.workers,
            escape(&run.kernel),
        ));
    }
    out
}

pub fn history_json(runs: &[RunSummary]) -> Result<String, EngineError> {
    serde_json::to_string_pretty(runs)
        .map_err(|error| EngineError::Platform(format!("export: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Kernel;
    use crate::profiles::Preset;

    fn report() -> RunReport {
        RunReport {
            config: Preset::Quick.config(),
            outcome: crate::report::Outcome::Completed,
            started_at_ms: 1,
            duration_ms: 2,
            bytes_allocated: 3 << 20,
            bytes_verified: 4,
            coverage_percent: 100.0,
            workers: 2,
            requested_isa: crate::config::InstructionSet::Auto,
            kernel: Kernel::Scalar,
            note: Some(String::from("a note, with a comma")),
            cache_bypass: false,
            errors_total: 0,
            errors_truncated: false,
            errors: vec![crate::report::ErrorRecord {
                index: 1,
                timestamp_ms: 10,
                elapsed_ms: 20,
                coverage_percent: 50.0,
                worker: 1,
                algorithm: crate::config::Algorithm::Checkerboard,
                expected: 0x5555_5555_5555_5555,
                actual: 0x5555_5555_5555_5554,
                xor: 1,
                address: 0x7FF0_0000_1000,
                offset_words: 512,
                page: 1,
            }],
            throughput_min_mbps: 1.0,
            throughput_avg_mbps: 2.0,
            throughput_max_mbps: 3.0,
            samples: Vec::new(),
            memory_total_mib: 16_384,
            memory_available_mib: 8_000,
            memory_allocated_mib: 3,
        }
    }

    #[test]
    fn csv_has_one_row_per_error() {
        let mut report = report();
        report.errors_total = 1;
        let csv = report_csv(&report);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[1].contains("checkerboard"));
        assert!(lines[1].contains("0x0000000000000001"));
    }

    #[test]
    fn csv_keeps_a_summary_row_without_errors() {
        let mut report = report();
        report.errors.clear();
        let csv = report_csv(&report);
        assert_eq!(csv.lines().count(), 2);
    }

    #[test]
    fn json_round_trips() {
        let report = report();
        let json = report_json(&report).expect("export");
        let back: RunReport = serde_json::from_str(&json).expect("import");
        assert_eq!(back, report);
    }

    #[test]
    fn csv_escapes_quotes_and_commas() {
        assert_eq!(escape("a,b"), "\"a,b\"");
        assert_eq!(escape("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(escape("plain"), "plain");
    }
}
