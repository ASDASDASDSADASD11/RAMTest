/**
 * The bridge to the Rust engine.
 *
 * In the desktop app every call goes to a Tauri command. In a browser preview
 * there is no engine, so a clearly labelled demo backend keeps the interface
 * explorable: the interface shows a preview badge, and no demo figure is ever
 * presented as a memory test result.
 */

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { save } from "@tauri-apps/plugin-dialog";

export const inTauri =
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export type AlgorithmId =
  | "pseudorandom"
  | "moving_inversions"
  | "walking_ones"
  | "walking_zeros"
  | "checkerboard"
  | "address_dependent"
  | "block_stride"
  | "retention";

export type InstructionSetId =
  | "auto"
  | "scalar"
  | "sse2"
  | "avx"
  | "avx2"
  | "avx512";

export type KernelId = "scalar" | "sse2" | "avx2" | "avx512";
export type RngKind = "system" | "fast" | "seeded";

export type MemorySpec =
  | { mode: "auto" }
  | { mode: "megabytes"; megabytes: number }
  | { mode: "percent"; percent: number };

export type WorkerSpec =
  | { mode: "auto" }
  | { mode: "manual"; threads: number };

export type Affinity =
  | { mode: "all" }
  | { mode: "mask"; mask: number }
  | { mode: "one_to_one" };

export type CacheMode =
  | { mode: "normal" }
  | { mode: "bypass"; require: boolean };

export interface StopConditions {
  stop_on_error: boolean;
  max_duration_secs: number | null;
  target_coverage: number | null;
}

export interface EngineConfig {
  memory: MemorySpec;
  workers: WorkerSpec;
  affinity: Affinity;
  instruction_set: InstructionSetId;
  cache_mode: CacheMode;
  sequence: AlgorithmId[];
  iterations: number;
  rng: RngKind;
  seed: number;
  stop: StopConditions;
  retention_hold_ms: number;
}

export interface CpuCapabilities {
  arch: string;
  brand: string;
  logical_cpus: number;
  sse2: boolean;
  avx: boolean;
  avx2: boolean;
  avx512: boolean;
  streaming: boolean;
}

export interface Plan {
  bytes: number;
  workers: number;
  per_worker: number[];
  reserve_bytes: number;
  available_bytes: number;
  total_bytes: number;
  note: string | null;
}

export interface MemoryInfo {
  total_bytes: number;
  available_bytes: number;
}

export interface SystemInfo {
  cpu: CpuCapabilities;
  memory_total_mib: number;
  memory_available_mib: number;
  engine_version: string;
  data_dir: string;
  history_count: number;
  sensors_available: boolean;
  logical_cpus: number;
}

export type RunStateId =
  | "allocating"
  | "running"
  | "paused"
  | "stopping"
  | "finished";

export interface Progress {
  state: RunStateId;
  elapsed_ms: number;
  bytes_verified: number;
  bytes_total: number;
  throughput_mbps: number;
  coverage_percent: number;
  errors: number;
  sweeps: number;
  pattern: AlgorithmId | null;
  workers: number;
  kernel: KernelId;
  note: string | null;
  requested_isa: InstructionSetId;
  cache_bypass: boolean;
}

export interface ErrorRecord {
  index: number;
  timestamp_ms: number;
  elapsed_ms: number;
  coverage_percent: number;
  worker: number;
  algorithm: AlgorithmId;
  expected: number;
  actual: number;
  xor: number;
  address: number;
  offset_words: number;
  page: number;
}

export interface Sample {
  t_ms: number;
  throughput_mbps: number;
  coverage_percent: number;
  errors: number;
}

export type Outcome =
  | "completed"
  | "errors_found"
  | "stopped_by_user"
  | "duration_reached"
  | "coverage_reached"
  | { failed: { reason: string } };

export interface RunReport {
  config: EngineConfig;
  outcome: Outcome;
  started_at_ms: number;
  duration_ms: number;
  bytes_allocated: number;
  bytes_verified: number;
  coverage_percent: number;
  workers: number;
  requested_isa: InstructionSetId;
  kernel: KernelId;
  note: string | null;
  cache_bypass: boolean;
  errors_total: number;
  errors_truncated: boolean;
  errors: ErrorRecord[];
  throughput_min_mbps: number;
  throughput_avg_mbps: number;
  throughput_max_mbps: number;
  samples: Sample[];
  memory_total_mib: number;
  memory_available_mib: number;
  memory_allocated_mib: number;
}

export interface RunSummary {
  id: number;
  started_at_ms: number;
  profile: string;
  outcome: Outcome;
  duration_ms: number;
  bytes_allocated: number;
  coverage_percent: number;
  errors_total: number;
  workers: number;
  kernel: KernelId;
}

export interface EngineNotice {
  kind: "started" | "progress" | "error" | "finished" | string;
  progress: Progress | null;
  error: ErrorRecord | null;
  report: RunReport | null;
  plan: Plan | null;
  cpu: CpuCapabilities | null;
  config: EngineConfig | null;
}

export interface RunStatus {
  active: boolean;
  finished: boolean;
  progress: Progress | null;
}

export interface PresetInfo {
  id: string;
  label: string;
  description: string;
}

export interface AlgorithmInfo {
  id: AlgorithmId;
  label: string;
  description: string;
}

export interface BenchResult {
  write_mbps: number;
  read_mbps: number;
  copy_mbps: number;
  latency_ns: number;
  bytes: number;
  threads: number;
  duration_ms: number;
  synthetic: boolean;
  note: string;
}

export interface Sensors {
  cpu_temperature_c: number | null;
  cpu_package_power_w: number | null;
  cpu_clock_mhz: number | null;
  dram_temperature_c: number | null;
  source: string;
}

/** Where one worker's region sits inside the whole allocation. */
export interface WorkerCoverage {
  worker: number;
  base_address: number;
  bytes: number;
  pages: number;
  /** Global page index where this worker's region starts. */
  first_page: number;
  verified_pages: number;
  error_pages: number;
}

/**
 * The heatmap grid, one character per cell:
 * `0` not verified, `1` partially verified, `2` fully verified,
 * `3` a mismatch was recorded in the cell.
 */
export interface CoverageSnapshot {
  columns: number;
  rows: number;
  /** 4 KiB pages covered by one cell (1 means one page per cell). */
  stride_pages: number;
  cells: string;
  total_pages: number;
  verified_pages: number;
  error_pages: number;
  workers: WorkerCoverage[];
}

/** Grid shape the Testing page asks for. */
export const HEATMAP_COLUMNS = 192;
export const HEATMAP_MAX_CELLS = 12288;

export interface Settings {
  theme: string;
  profile: string;
  beep_on_error: boolean;
  beep_on_finish: boolean;
  autostart: boolean;
  auto_stop_duration: boolean;
  auto_stop_coverage: boolean;
  hwinfo: boolean;
  reduce_motion: boolean;
  config: EngineConfig;
}

export const STANDARD_SEQUENCE: AlgorithmId[] = [
  "pseudorandom",
  "moving_inversions",
  "walking_ones",
  "walking_zeros",
  "checkerboard",
  "address_dependent",
  "block_stride",
];

export function standardConfig(): EngineConfig {
  return {
    memory: { mode: "auto" },
    workers: { mode: "auto" },
    affinity: { mode: "all" },
    instruction_set: "auto",
    cache_mode: { mode: "normal" },
    sequence: [...STANDARD_SEQUENCE],
    iterations: 1,
    rng: "fast",
    seed: 0x1a2b3c4d5e6f7081,
    stop: { stop_on_error: true, max_duration_secs: null, target_coverage: null },
    retention_hold_ms: 50,
  };
}

export function defaultSettings(): Settings {
  return {
    theme: "dark",
    profile: "standard",
    beep_on_error: true,
    beep_on_finish: false,
    autostart: false,
    auto_stop_duration: false,
    auto_stop_coverage: false,
    hwinfo: false,
    reduce_motion: false,
    config: standardConfig(),
  };
}

export function outcomeKind(outcome: Outcome): string {
  return typeof outcome === "string" ? outcome : "failed";
}

export function outcomeLabel(outcome: Outcome): string {
  if (typeof outcome === "object") {
    return "failed to start";
  }
  switch (outcome) {
    case "completed":
      return "completed";
    case "errors_found":
      return "errors found";
    case "stopped_by_user":
      return "stopped";
    case "duration_reached":
      return "duration reached";
    case "coverage_reached":
      return "coverage reached";
    default:
      return "failed";
  }
}

export function isPass(outcome: Outcome): boolean {
  return outcome === "completed";
}

export function isStopped(outcome: Outcome): boolean {
  return (
    outcome === "stopped_by_user" ||
    outcome === "duration_reached" ||
    outcome === "coverage_reached"
  );
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

export function systemInfo(): Promise<SystemInfo> {
  return inTauri ? invoke<SystemInfo>("system_info") : preview.systemInfo();
}

export function cpuCapabilities(): Promise<CpuCapabilities> {
  return inTauri ? invoke<CpuCapabilities>("cpu_capabilities") : preview.cpu();
}

export function memoryInfo(): Promise<MemoryInfo> {
  return inTauri ? invoke<MemoryInfo>("memory_info") : preview.memory();
}

export function presets(): Promise<PresetInfo[]> {
  return inTauri
    ? invoke<PresetInfo[]>("presets")
    : Promise.resolve(PREVIEW_PRESETS.map((preset) => ({ ...preset })));
}

export function algorithms(): Promise<AlgorithmInfo[]> {
  return inTauri
    ? invoke<AlgorithmInfo[]>("algorithms")
    : Promise.resolve(PREVIEW_ALGORITHMS.map((item) => ({ ...item })));
}

export function profileConfig(profile: string): Promise<EngineConfig> {
  return inTauri
    ? invoke<EngineConfig>("profile_config", { profile })
    : preview.profileConfig(profile);
}

export function saveCustomProfile(config: EngineConfig): Promise<void> {
  return inTauri
    ? invoke<void>("save_custom_profile", { config })
    : Promise.resolve();
}

export function settingsGet(): Promise<Settings> {
  return inTauri ? invoke<Settings>("settings_get") : preview.settingsGet();
}

export function settingsSet(settings: Settings): Promise<void> {
  return inTauri
    ? invoke<void>("settings_set", { settings })
    : preview.settingsSet(settings);
}

export function startTest(
  config: EngineConfig,
): Promise<{ plan: Plan; cpu: CpuCapabilities; memory: MemoryInfo }> {
  return inTauri ? invoke("start_test", { config }) : preview.startTest(config);
}

export function pauseTest(): Promise<void> {
  return inTauri ? invoke<void>("pause_test") : preview.pause();
}

export function resumeTest(): Promise<void> {
  return inTauri ? invoke<void>("resume_test") : preview.resume();
}

export function stopTest(): Promise<void> {
  return inTauri ? invoke<void>("stop_test") : preview.stop();
}

export function testStatus(): Promise<RunStatus> {
  return inTauri ? invoke<RunStatus>("test_status") : preview.status();
}

export function finishTest(): Promise<RunReport | null> {
  return inTauri ? invoke<RunReport | null>("finish_test") : preview.finish();
}

export function lastReport(): Promise<RunReport | null> {
  return inTauri ? invoke<RunReport | null>("last_report") : preview.lastReport();
}

export function historyList(limit = 200): Promise<RunSummary[]> {
  return inTauri
    ? invoke<RunSummary[]>("history_list", { limit })
    : preview.historyList(limit);
}

export function historyLoad(id: number): Promise<RunReport | null> {
  return inTauri
    ? invoke<RunReport | null>("history_load", { id })
    : preview.historyLoad(id);
}

export function historyDelete(id: number): Promise<boolean> {
  return inTauri
    ? invoke<boolean>("history_delete", { id })
    : preview.historyDelete(id);
}

export function historyClear(): Promise<number> {
  return inTauri ? invoke<number>("history_clear") : preview.historyClear();
}

export async function exportReport(
  format: "csv" | "json",
  id: number | null,
): Promise<string | null> {
  if (!inTauri) {
    return null;
  }
  const stamp = new Date().toISOString().slice(0, 19).replace(/[:T]/g, "-");
  const path = await save({
    title: `Export run as ${format.toUpperCase()}`,
    defaultPath: `ramtest-${stamp}.${format}`,
    filters: [{ name: format.toUpperCase(), extensions: [format] }],
  });
  if (!path) {
    return null;
  }
  return invoke<string>("export_report", { id, path, format });
}

export async function exportHistory(
  format: "csv" | "json",
): Promise<string | null> {
  if (!inTauri) {
    return null;
  }
  const stamp = new Date().toISOString().slice(0, 19).replace(/[:T]/g, "-");
  const path = await save({
    title: `Export history as ${format.toUpperCase()}`,
    defaultPath: `ramtest-history-${stamp}.${format}`,
    filters: [{ name: format.toUpperCase(), extensions: [format] }],
  });
  if (!path) {
    return null;
  }
  return invoke<string>("export_history", { path, format });
}

export function runBenchmark(config: {
  bytes: number;
  threads: number;
  passes: number;
}): Promise<BenchResult> {
  return inTauri
    ? invoke<BenchResult>("run_benchmark", { config })
    : preview.benchmark(config);
}

export function sensors(): Promise<Sensors | null> {
  return inTauri ? invoke<Sensors | null>("sensors") : Promise.resolve(null);
}

export function coverageSnapshot(
  columns: number,
  maxCells: number,
): Promise<CoverageSnapshot | null> {
  return inTauri
    ? invoke<CoverageSnapshot | null>("coverage_snapshot", { columns, maxCells })
    : preview.coverageSnapshot(columns, maxCells);
}

export function openDataDir(): Promise<string> {
  return inTauri ? invoke<string>("open_data_dir") : Promise.resolve("preview");
}

export async function onEngineEvent(
  handler: (notice: EngineNotice) => void,
): Promise<UnlistenFn> {
  if (inTauri) {
    return listen<EngineNotice>("engine://event", (event) =>
      handler(event.payload),
    );
  }
  return preview.subscribe(handler);
}

// ---------------------------------------------------------------------------
// Preview backend (browser only)
// ---------------------------------------------------------------------------

const PREVIEW_PRESETS: PresetInfo[] = [
  { id: "quick", label: "Quick", description: "A short check: random and checkerboard passes." },
  { id: "standard", label: "Standard", description: "Automatic memory and threads, seven patterns, one pass." },
  { id: "extended", label: "Extended", description: "Two passes of every pattern, including retention." },
  { id: "maximum_coverage", label: "Maximum Coverage", description: "Every pattern, three passes, no time limit." },
  { id: "custom", label: "Custom", description: "Your own configuration." },
];

const PREVIEW_ALGORITHMS: AlgorithmInfo[] = [
  { id: "pseudorandom", label: "Pseudorandom", description: "Write random words, read them back, compare." },
  { id: "moving_inversions", label: "Moving inversions", description: "Invert through memory, then a carry chain." },
  { id: "walking_ones", label: "Walking ones", description: "A single set bit at each of 64 positions." },
  { id: "walking_zeros", label: "Walking zeros", description: "A single clear bit at each of 64 positions." },
  { id: "checkerboard", label: "Checkerboard", description: "Alternating 0x55/0xAA words, both ways." },
  { id: "address_dependent", label: "Address dependent", description: "A hash of each word's own address." },
  { id: "block_stride", label: "Block / stride", description: "Blocks walked with a coprime stride." },
  { id: "retention", label: "Retention", description: "Write, hold, read back." },
];

const PREVIEW_NOTE = "preview figures: no memory is allocated";

interface PreviewState {
  timer: number;
  listeners: Set<(notice: EngineNotice) => void>;
  config: EngineConfig | null;
  progress: Progress | null;
  startedAt: number;
  paused: boolean;
  report: RunReport | null;
  history: RunSummary[];
  reports: Map<number, RunReport>;
  nextId: number;
}

const state: PreviewState = {
  timer: 0,
  listeners: new Set(),
  config: null,
  progress: null,
  startedAt: 0,
  paused: false,
  report: null,
  history: [],
  reports: new Map(),
  nextId: 1,
};

function emit(notice: EngineNotice) {
  state.listeners.forEach((listener) => listener(notice));
}

function emptyNotice(kind: string): EngineNotice {
  return {
    kind,
    progress: null,
    error: null,
    report: null,
    plan: null,
    cpu: null,
    config: null,
  };
}

function previewCpu(): CpuCapabilities {
  return {
    arch: "preview",
    brand: "Preview — the Rust engine is not running",
    logical_cpus: 8,
    sse2: true,
    avx: true,
    avx2: true,
    avx512: false,
    streaming: true,
  };
}

function previewPlan(config: EngineConfig): Plan {
  const total = 16 * 1024 * 1024 * 1024;
  const available = 9 * 1024 * 1024 * 1024;
  const mib =
    config.memory.mode === "megabytes"
      ? config.memory.megabytes
      : config.memory.mode === "percent"
        ? Math.round((available / (1024 * 1024)) * (config.memory.percent / 100))
        : 3072;
  const workers =
    config.workers.mode === "manual" ? config.workers.threads : 8;
  const per = Math.floor((mib * 1024 * 1024) / workers / 4096) * 4096;
  return {
    bytes: per * workers,
    workers,
    per_worker: Array.from({ length: workers }, () => per),
    reserve_bytes: Math.max(0, available - per * workers),
    available_bytes: available,
    total_bytes: total,
    note: PREVIEW_NOTE,
  };
}

function completeRun(kind: "completed" | "stopped_by_user", bytesAllocated: number) {
  window.clearInterval(state.timer);
  const progress = state.progress;
  if (!progress) {
    return;
  }
  const config = state.config ?? standardConfig();
  const report: RunReport = {
    config,
    outcome: kind,
    started_at_ms: state.startedAt,
    duration_ms: progress.elapsed_ms,
    bytes_allocated: bytesAllocated,
    bytes_verified: progress.bytes_verified,
    coverage_percent: progress.coverage_percent,
    workers: progress.workers,
    requested_isa: config.instruction_set,
    kernel: progress.kernel,
    note: PREVIEW_NOTE,
    cache_bypass: progress.cache_bypass,
    errors_total: 0,
    errors_truncated: false,
    errors: [],
    throughput_min_mbps: progress.throughput_mbps,
    throughput_avg_mbps: progress.throughput_mbps,
    throughput_max_mbps: progress.throughput_mbps,
    samples: [],
    memory_total_mib: 16 * 1024,
    memory_available_mib: 9 * 1024,
    memory_allocated_mib: bytesAllocated >> 20,
  };
  state.report = report;
  state.progress = { ...progress, state: "finished" };

  const id = state.nextId++;
  state.reports.set(id, report);
  state.history.unshift({
    id,
    started_at_ms: report.started_at_ms,
    profile: "preview",
    outcome: report.outcome,
    duration_ms: report.duration_ms,
    bytes_allocated: report.bytes_allocated,
    coverage_percent: report.coverage_percent,
    errors_total: report.errors_total,
    workers: report.workers,
    kernel: report.kernel,
  });

  emit({ ...emptyNotice("finished"), report });
}

function tick(plan: Plan) {
  const progress = state.progress;
  if (!progress) {
    return;
  }
  if (state.paused) {
    emit({
      ...emptyNotice("progress"),
      progress: { ...progress, state: "paused" },
    });
    return;
  }
  const elapsed = Date.now() - state.startedAt;
  const throughput = 640 + Math.sin(elapsed / 4000) * 90;
  const verified = Math.min(
    progress.bytes_total,
    progress.bytes_verified + (throughput * 1024 * 1024) / 4,
  );
  const coverage = Math.min(100, (verified / Math.max(1, progress.bytes_total)) * 100);
  const sequence = state.config?.sequence ?? STANDARD_SEQUENCE;
  const pattern = sequence[Math.min(sequence.length - 1, Math.floor((coverage / 100) * sequence.length))];

  state.progress = {
    ...progress,
    state: "running",
    elapsed_ms: elapsed,
    bytes_verified: verified,
    throughput_mbps: throughput,
    coverage_percent: coverage,
    pattern: pattern ?? null,
  };

  emit({ ...emptyNotice("progress"), progress: state.progress });

  if (coverage >= 100) {
    completeRun("completed", plan.bytes);
  }
}

const preview = {
  subscribe(handler: (notice: EngineNotice) => void): UnlistenFn {
    state.listeners.add(handler);
    return () => {
      state.listeners.delete(handler);
    };
  },

  systemInfo(): Promise<SystemInfo> {
    return Promise.resolve({
      cpu: previewCpu(),
      memory_total_mib: 16 * 1024,
      memory_available_mib: 9 * 1024,
      engine_version: "preview",
      data_dir: "preview",
      history_count: state.history.length,
      sensors_available: false,
      logical_cpus: 8,
    });
  },

  cpu(): Promise<CpuCapabilities> {
    return Promise.resolve(previewCpu());
  },

  memory(): Promise<MemoryInfo> {
    return Promise.resolve({
      total_bytes: 16 * 1024 * 1024 * 1024,
      available_bytes: 9 * 1024 * 1024 * 1024,
    });
  },

  profileConfig(profile: string): Promise<EngineConfig> {
    const config = standardConfig();
    if (profile === "quick") {
      config.sequence = ["pseudorandom", "checkerboard"];
      config.stop.target_coverage = 100;
      config.stop.max_duration_secs = 900;
    } else if (profile === "extended") {
      config.sequence = [...STANDARD_SEQUENCE, "retention"];
      config.iterations = 2;
    } else if (profile === "maximum_coverage") {
      config.sequence = [...STANDARD_SEQUENCE, "retention"];
      config.iterations = 3;
      config.retention_hold_ms = 250;
    }
    return Promise.resolve(config);
  },

  settingsGet(): Promise<Settings> {
    try {
      const stored = window.localStorage.getItem("ramtest.preview.settings");
      if (stored) {
        return Promise.resolve(JSON.parse(stored) as Settings);
      }
    } catch {
      /* a corrupt preview setting falls back to the defaults */
    }
    return Promise.resolve(defaultSettings());
  },

  settingsSet(settings: Settings): Promise<void> {
    window.localStorage.setItem("ramtest.preview.settings", JSON.stringify(settings));
    return Promise.resolve();
  },

  startTest(
    config: EngineConfig,
  ): Promise<{ plan: Plan; cpu: CpuCapabilities; memory: MemoryInfo }> {
    const plan = previewPlan(config);
    const cpu = previewCpu();
    state.config = config;
    state.startedAt = Date.now();
    state.paused = false;
    state.report = null;
    state.progress = {
      state: "running",
      elapsed_ms: 0,
      bytes_verified: 0,
      bytes_total: plan.bytes,
      throughput_mbps: 0,
      coverage_percent: 0,
      errors: 0,
      sweeps: 0,
      pattern: config.sequence[0] ?? null,
      workers: plan.workers,
      kernel: "avx2",
      note: PREVIEW_NOTE,
      requested_isa: config.instruction_set,
      cache_bypass: config.cache_mode.mode === "bypass",
    };
    emit({ ...emptyNotice("started"), plan, cpu, config });
    window.clearInterval(state.timer);
    state.timer = window.setInterval(() => tick(plan), 250);
    return Promise.resolve({
      plan,
      cpu,
      memory: {
        total_bytes: 16 * 1024 * 1024 * 1024,
        available_bytes: 9 * 1024 * 1024 * 1024,
      },
    });
  },

  pause(): Promise<void> {
    state.paused = true;
    return Promise.resolve();
  },

  resume(): Promise<void> {
    state.paused = false;
    state.startedAt = Date.now() - (state.progress?.elapsed_ms ?? 0);
    return Promise.resolve();
  },

  stop(): Promise<void> {
    completeRun("stopped_by_user", state.progress?.bytes_total ?? 0);
    return Promise.resolve();
  },

  status(): Promise<RunStatus> {
    return Promise.resolve({
      active: state.progress !== null,
      finished: state.progress?.state === "finished",
      progress: state.progress,
    });
  },

  finish(): Promise<RunReport | null> {
    window.clearInterval(state.timer);
    return Promise.resolve(state.report);
  },

  lastReport(): Promise<RunReport | null> {
    return Promise.resolve(state.report);
  },

  historyList(limit: number): Promise<RunSummary[]> {
    return Promise.resolve(state.history.slice(0, limit));
  },

  historyLoad(id: number): Promise<RunReport | null> {
    return Promise.resolve(state.reports.get(id) ?? null);
  },

  historyDelete(id: number): Promise<boolean> {
    state.history = state.history.filter((run) => run.id !== id);
    state.reports.delete(id);
    return Promise.resolve(true);
  },

  historyClear(): Promise<number> {
    const count = state.history.length;
    state.history = [];
    state.reports.clear();
    return Promise.resolve(count);
  },

  benchmark(config: { bytes: number }): Promise<BenchResult> {
    const scale = Math.min(1, config.bytes / (256 * 1024 * 1024));
    return Promise.resolve({
      write_mbps: 9800 * scale,
      read_mbps: 14200 * scale,
      copy_mbps: 11000 * scale,
      latency_ns: 68,
      bytes: config.bytes,
      threads: 1,
      duration_ms: 0,
      synthetic: true,
      note: "preview figures: no buffer is measured",
    });
  },

  coverageSnapshot(columns: number, maxCells: number): Promise<CoverageSnapshot | null> {
    const progress = state.progress;
    if (!progress) {
      return Promise.resolve(null);
    }
    const cols = Math.min(256, Math.max(16, Math.round(columns)));
    const max = Math.min(65536, Math.max(256, Math.round(maxCells)));
    const totalPages = Math.max(1, Math.floor(progress.bytes_total / 4096));
    const stride = Math.max(1, Math.ceil(totalPages / max));
    const used = Math.max(1, Math.ceil(totalPages / stride));
    const rows = Math.max(1, Math.ceil(used / cols));
    const count = rows * cols;
    const verifiedPages = Math.min(
      totalPages,
      Math.floor((progress.coverage_percent / 100) * totalPages),
    );
    let cells = "";
    for (let index = 0; index < count; index++) {
      const start = index * stride;
      if (start >= totalPages) cells += "0";
      else if (start + stride <= verifiedPages) cells += "2";
      else if (start < verifiedPages) cells += "1";
      else cells += "0";
    }
    return Promise.resolve({
      columns: cols,
      rows,
      stride_pages: stride,
      cells,
      total_pages: totalPages,
      verified_pages: verifiedPages,
      error_pages: 0,
      workers: [
        {
          worker: 0,
          base_address: 0x10000000,
          bytes: progress.bytes_total,
          pages: totalPages,
          first_page: 0,
          verified_pages: verifiedPages,
          error_pages: 0,
        },
      ],
    });
  },
};
