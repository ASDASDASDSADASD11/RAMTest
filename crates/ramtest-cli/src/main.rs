//! `ramtest` — the scriptable half of RAMTest.
//!
//! Exit codes, so a script can tell what happened:
//!
//! * `0` — every iteration finished and no word mismatched (a pass);
//! * `1` — at least one word read back different from what was written;
//! * `2` — the configuration was refused (bad value, memory too small, an
//!   instruction set this CPU does not implement);
//! * `3` — the run did not finish: a duration or coverage limit stopped it;
//! * `4` — the engine failed internally (allocation, thread, storage).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use clap::{Parser, Subcommand};
use ramtest_engine::bench::{self, BenchConfig};
use ramtest_engine::history::History;
use ramtest_engine::{
    arch, export, memory, Affinity, Algorithm, CacheMode, EngineConfig, EngineEvent,
    InstructionSet, MemorySpec, Outcome, Preset, RngKind, Test, WorkerSpec,
};

const EXIT_PASS: i32 = 0;
const EXIT_ERRORS: i32 = 1;
const EXIT_CONFIG: i32 = 2;
const EXIT_INCOMPLETE: i32 = 3;
const EXIT_FAILED: i32 = 4;

#[derive(Debug, Parser)]
#[command(
    name = "ramtest",
    version,
    about = "Verify physical memory with real allocate, write, read and compare loops",
    long_about = None
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run a memory test and report what was verified.
    Run(RunArgs),
    /// List stored runs.
    History(HistoryArgs),
    /// Measure bandwidth and latency (synthetic: not a stress test).
    Benchmark(BenchArgs),
    /// Show this machine's CPU, memory and the kernel that would be used.
    Info,
}

#[derive(Debug, clap::Args)]
struct RunArgs {
    /// Take this many MiB. Refused when it does not leave Windows its reserve.
    #[arg(long, value_name = "MIB")]
    memory: Option<u64>,
    /// Take this percentage of the memory available right now.
    #[arg(long, value_name = "PERCENT")]
    percent: Option<f64>,
    /// Worker threads.
    #[arg(long, value_name = "N")]
    threads: Option<usize>,
    /// Processor bitmask for the workers (`--affinity 0xff`), or `one-to-one`.
    #[arg(long, value_name = "MASK")]
    affinity: Option<String>,
    /// Instruction set: auto, scalar, sse2, avx, avx2, avx512.
    #[arg(long, value_name = "ISA", default_value = "auto")]
    isa: String,
    /// Use cache-bypass access (best effort).
    #[arg(long)]
    bypass: bool,
    /// Refuse to run when cache bypass is unavailable.
    #[arg(long)]
    require_bypass: bool,
    /// Patterns, comma separated (`pseudorandom,checkerboard`); `all` for all.
    #[arg(long, value_name = "LIST", default_value = "standard")]
    algorithm: String,
    /// How often the whole sequence runs.
    #[arg(long, value_name = "N", default_value_t = 1)]
    iterations: u32,
    /// Stop after this many seconds.
    #[arg(long, value_name = "SECS")]
    duration: Option<f64>,
    /// Stop once this percentage of the allocation has been verified.
    #[arg(long, value_name = "PERCENT")]
    coverage: Option<f64>,
    /// Keep running after an error instead of stopping at the first one.
    #[arg(long)]
    keep_going: bool,
    /// Seed for the pattern generator.
    #[arg(long, value_name = "N")]
    seed: Option<u64>,
    /// RNG: system, fast or seeded (reproducible).
    #[arg(long, value_name = "KIND", default_value = "seeded")]
    rng: String,
    /// Start from a named profile instead of the flags above.
    #[arg(long, value_name = "NAME")]
    profile: Option<String>,
    /// Write the report here as JSON.
    #[arg(long, value_name = "PATH")]
    json: Option<PathBuf>,
    /// Write the report here as CSV.
    #[arg(long, value_name = "PATH")]
    csv: Option<PathBuf>,
    /// History database to append to (default: the app's).
    #[arg(long, value_name = "PATH")]
    history: Option<PathBuf>,
    /// Do not write the run to any history.
    #[arg(long)]
    no_history: bool,
    /// Print only the final summary.
    #[arg(long)]
    quiet: bool,
}

#[derive(Debug, clap::Args)]
struct HistoryArgs {
    /// How many runs to list.
    #[arg(long, value_name = "N", default_value_t = 20)]
    limit: usize,
    /// History database to read (default: the app's).
    #[arg(long, value_name = "PATH")]
    history: Option<PathBuf>,
    /// Print the list as JSON.
    #[arg(long)]
    json: bool,
    /// Print the list as CSV.
    #[arg(long)]
    csv: bool,
}

#[derive(Debug, clap::Args)]
struct BenchArgs {
    /// Bytes per buffer, in MiB.
    #[arg(long, value_name = "MIB", default_value_t = 256)]
    memory: u64,
    /// Threads for the scaling measurement.
    #[arg(long, value_name = "N", default_value_t = 1)]
    threads: usize,
    /// Passes per measurement.
    #[arg(long, value_name = "N", default_value_t = 3)]
    passes: u32,
    /// Print the result as JSON.
    #[arg(long)]
    json: bool,
}

fn main() {
    let cli = Cli::parse();
    let code = match cli.command {
        Command::Run(args) => run(args),
        Command::History(args) => history(args),
        Command::Benchmark(args) => benchmark(args),
        Command::Info => info(),
    };
    std::process::exit(code);
}

fn run(args: RunArgs) -> i32 {
    let config = match build_config(&args) {
        Ok(config) => config,
        Err(message) => {
            eprintln!("ramtest: {message}");
            return EXIT_CONFIG;
        }
    };

    let quiet = args.quiet;
    let verbose = !quiet;

    if verbose {
        println!("{}", config.describe());
    }

    let started = Instant::now();
    let test = match Test::start(config.clone(), Arc::new(|_event: EngineEvent| {})) {
        Ok(test) => test,
        Err(error) => {
            eprintln!("ramtest: {error}");
            return EXIT_CONFIG;
        }
    };

    if verbose {
        let plan = test.plan();
        println!(
            "{} MiB across {} threads ({} MiB reserved for Windows)",
            plan.bytes >> 20,
            plan.workers,
            plan.reserve_bytes >> 20
        );
        let cpu = test.cpu();
        println!("{}", cpu.describe());
        let progress = test.progress();
        if let Some(note) = &progress.note {
            println!("note: {note}");
        }
    }

    // Poll rather than print from the emitter: the CLI keeps one thread and
    // prints at a readable rate.
    if verbose {
        let mut last_print = Instant::now();
        while !test.is_finished() {
            std::thread::sleep(Duration::from_millis(100));
            if last_print.elapsed() >= Duration::from_millis(1000) {
                last_print = Instant::now();
                let progress = test.progress();
                println!(
                    "  {:.1}% verified, {:.0} MiB/s, {} errors, {:.0}s",
                    progress.coverage_percent,
                    progress.throughput_mbps,
                    progress.errors,
                    progress.elapsed_ms as f64 / 1000.0
                );
            }
        }
    }

    let report = match test.join() {
        Some(report) => report,
        None => {
            eprintln!("ramtest: the run produced no report");
            return EXIT_FAILED;
        }
    };

    if let Some(path) = &args.json {
        if let Err(message) = write_file(path, export::report_json(&report)) {
            eprintln!("ramtest: {message}");
            return EXIT_FAILED;
        }
    }
    if let Some(path) = &args.csv {
        if let Err(message) = write_file(path, Ok(export::report_csv(&report))) {
            eprintln!("ramtest: {message}");
            return EXIT_FAILED;
        }
    }

    if !args.no_history {
        if let Some(path) = history_path(args.history.clone()) {
            match History::open(&path).and_then(|history| {
                history.remember(args.profile.as_deref().unwrap_or("cli"), &report)
            }) {
                Ok(_) => {
                    if verbose {
                        println!("history: {}", path.display());
                    }
                }
                Err(error) => eprintln!("ramtest: could not write the history: {error}"),
            }
        }
    }

    println!("{}", report.summary());
    if report.errors_truncated {
        println!(
            "note: {} mismatches recorded, {} found",
            report.errors.len(),
            report.errors_total
        );
    }
    for error in report.errors.iter().take(10) {
        println!(
            "  #{} {} worker {} address {:#x} expected {:#018x} got {:#018x} (xor {:#x})",
            error.index,
            error.algorithm.id(),
            error.worker,
            error.address,
            error.expected,
            error.actual,
            error.xor
        );
    }
    if verbose {
        println!(
            "elapsed {:.1}s, {} MiB verified",
            started.elapsed().as_secs_f64(),
            report.bytes_verified >> 20
        );
    }

    match report.outcome {
        Outcome::Completed => EXIT_PASS,
        Outcome::Failed { .. } => EXIT_FAILED,
        Outcome::StoppedByUser | Outcome::DurationReached | Outcome::CoverageReached => {
            EXIT_INCOMPLETE
        }
        Outcome::ErrorsFound => EXIT_ERRORS,
    }
}

fn write_file(path: &PathBuf, content: Result<String, ramtest_engine::EngineError>) -> Result<(), String> {
    let content = content.map_err(|error| error.to_string())?;
    std::fs::write(path, content).map_err(|error| format!("could not write {}: {error}", path.display()))
}

fn build_config(args: &RunArgs) -> Result<EngineConfig, String> {
    if let Some(profile) = &args.profile {
        let preset = Preset::ALL
            .iter()
            .copied()
            .find(|preset| preset.id() == profile.to_lowercase().replace('-', "_"))
            .ok_or_else(|| format!("unknown profile `{profile}`: quick, standard, extended, maximum-coverage"))?;
        let mut config = preset.config();
        apply_overrides(&mut config, args)?;
        config.validate().map_err(|error| error.to_string())?;
        return Ok(config);
    }

    let mut config = EngineConfig::standard();
    config.memory = match (args.memory, args.percent) {
        (Some(_), Some(_)) => {
            return Err(String::from("use either --memory or --percent, not both"))
        }
        (Some(mib), None) => MemorySpec::Megabytes { megabytes: mib },
        (None, Some(percent)) => MemorySpec::Percent { percent },
        (None, None) => MemorySpec::Auto,
    };
    apply_overrides(&mut config, args)?;
    config.validate().map_err(|error| error.to_string())?;
    Ok(config)
}

fn apply_overrides(config: &mut EngineConfig, args: &RunArgs) -> Result<(), String> {
    if let Some(threads) = args.threads {
        config.workers = WorkerSpec::Manual { threads };
    }
    if let Some(affinity) = &args.affinity {
        config.affinity = parse_affinity(affinity)?;
    }
    config.instruction_set = parse_isa(&args.isa)?;
    if args.bypass {
        config.cache_mode = CacheMode::Bypass {
            require: args.require_bypass,
        };
    } else if args.require_bypass {
        return Err(String::from("--require-bypass needs --bypass"));
    }
    if args.algorithm != "standard" {
        config.sequence = parse_algorithms(&args.algorithm)?;
    }
    config.iterations = args.iterations;
    config.stop.max_duration_secs = args.duration;
    config.stop.target_coverage = args.coverage;
    config.stop.stop_on_error = !args.keep_going;
    if let Some(seed) = args.seed {
        config.seed = seed;
    }
    config.rng = match args.rng.to_lowercase().as_str() {
        "system" => RngKind::System,
        "fast" => RngKind::Fast,
        "seeded" => RngKind::Seeded,
        other => return Err(format!("unknown rng `{other}`: system, fast, seeded")),
    };
    Ok(())
}

fn parse_affinity(value: &str) -> Result<Affinity, String> {
    if value.eq_ignore_ascii_case("one-to-one") || value.eq_ignore_ascii_case("one_to_one") {
        return Ok(Affinity::OneToOne);
    }
    let text = value.trim_start_matches("0x").trim_start_matches("0X");
    let mask = u64::from_str_radix(text, 16)
        .map_err(|_| format!("`{value}` is not a hex processor mask"))?;
    Ok(Affinity::Mask { mask })
}

fn parse_isa(value: &str) -> Result<InstructionSet, String> {
    match value.to_lowercase().as_str() {
        "auto" => Ok(InstructionSet::Auto),
        "scalar" => Ok(InstructionSet::Scalar),
        "sse2" => Ok(InstructionSet::Sse2),
        "avx" => Ok(InstructionSet::Avx),
        "avx2" => Ok(InstructionSet::Avx2),
        "avx512" | "avx-512" => Ok(InstructionSet::Avx512),
        other => Err(format!("unknown instruction set `{other}`")),
    }
}

fn parse_algorithms(value: &str) -> Result<Vec<Algorithm>, String> {
    if value.eq_ignore_ascii_case("all") {
        return Ok(Algorithm::ALL.to_vec());
    }
    let mut sequence = Vec::new();
    for item in value.split(',') {
        let item = item.trim().to_lowercase().replace('-', "_");
        if item.is_empty() {
            continue;
        }
        let algorithm = Algorithm::ALL
            .iter()
            .copied()
            .find(|algorithm| algorithm.id() == item)
            .ok_or_else(|| {
                format!(
                    "unknown pattern `{item}`: {}",
                    Algorithm::ALL
                        .iter()
                        .map(|algorithm| algorithm.id())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })?;
        sequence.push(algorithm);
    }
    if sequence.is_empty() {
        return Err(String::from("no pattern selected"));
    }
    Ok(sequence)
}

fn history_path(explicit: Option<PathBuf>) -> Option<PathBuf> {
    explicit.or_else(|| {
        let default = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|dir| dir.join("RAMTest").join("history.sqlite"));
        default.or_else(|| Some(PathBuf::from("ramtest-history.sqlite")))
    })
}

fn history(args: HistoryArgs) -> i32 {
    let Some(path) = history_path(args.history.clone()) else {
        eprintln!("ramtest: no history database path");
        return EXIT_FAILED;
    };
    let history = match History::open(&path) {
        Ok(history) => history,
        Err(error) => {
            eprintln!("ramtest: {error}");
            return EXIT_FAILED;
        }
    };
    let runs = match history.list(args.limit) {
        Ok(runs) => runs,
        Err(error) => {
            eprintln!("ramtest: {error}");
            return EXIT_FAILED;
        }
    };

    if args.json {
        match export::history_json(&runs) {
            Ok(json) => println!("{json}"),
            Err(error) => {
                eprintln!("ramtest: {error}");
                return EXIT_FAILED;
            }
        }
        return EXIT_PASS;
    }
    if args.csv {
        print!("{}", export::history_csv(&runs));
        return EXIT_PASS;
    }

    if runs.is_empty() {
        println!("no stored runs in {}", path.display());
        return EXIT_PASS;
    }
    println!(
        "{:<6} {:<20} {:<10} {:>8} {:>9} {:>7} {:>8}",
        "id", "started", "profile", "minutes", "coverage", "errors", "kernel"
    );
    for run in &runs {
        let started = chrono::DateTime::from_timestamp_millis(run.started_at_ms as i64)
            .map(|time| time.format("%Y-%m-%d %H:%M:%S").to_string())
            .unwrap_or_else(|| String::from("?"));
        println!(
            "{:<6} {:<20} {:<10} {:>8.1} {:>8.1}% {:>7} {:>8}",
            run.id,
            started,
            run.profile,
            run.duration_ms as f64 / 60_000.0,
            run.coverage_percent,
            run.errors_total,
            run.kernel
        );
    }
    EXIT_PASS
}

fn benchmark(args: BenchArgs) -> i32 {
    let config = BenchConfig {
        bytes: args.memory.saturating_mul(1 << 20),
        threads: args.threads,
        passes: args.passes,
    };
    let result = match bench::run(config) {
        Ok(result) => result,
        Err(error) => {
            eprintln!("ramtest: {error}");
            return EXIT_FAILED;
        }
    };

    if args.json {
        match serde_json::to_string_pretty(&result) {
            Ok(json) => println!("{json}"),
            Err(error) => {
                eprintln!("ramtest: {error}");
                return EXIT_FAILED;
            }
        }
    } else {
        println!("{}", result.summary());
        println!("{} ({} MiB, {} threads)", result.note, result.bytes >> 20, result.threads);
    }
    EXIT_PASS
}

fn info() -> i32 {
    let cpu = arch::detect();
    let info = memory::system_memory();
    println!("{}", cpu.describe());
    println!("architecture: {}", cpu.arch);
    println!(
        "memory: {} MiB in total, {} MiB available now",
        info.total_mib(),
        info.available_mib()
    );

    match arch::resolve(InstructionSet::Auto, &cpu) {
        Ok(resolved) => {
            println!("auto resolves to the {} kernel", resolved.kernel.label());
            if let Some(note) = resolved.note {
                println!("note: {note}");
            }
        }
        Err(error) => println!("auto cannot resolve: {error}"),
    }

    if let Some(data) = std::env::var_os("APPDATA") {
        println!(
            "history: {}",
            PathBuf::from(data).join("RAMTest").join("history.sqlite").display()
        );
    }
    println!("engine: {}", ramtest_engine::version());
    EXIT_PASS
}
