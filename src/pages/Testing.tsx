import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  AlertTriangle,
  CircleCheck,
  CircleStop,
  Pause,
  Play,
  RotateCcw,
  Square,
  Thermometer,
} from "lucide-react";
import { useApp } from "@/lib/app";
import { CoverageRing, type RingTone } from "@/components/CoverageRing";
import { StatTile } from "@/components/StatTile";
import { ThroughputChart } from "@/components/ThroughputChart";
import { CoverageHeatmap } from "@/components/CoverageHeatmap";
import { ErrorLog } from "@/components/ErrorLog";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { formatDuration, formatMiB, formatPercent, formatThroughput } from "@/lib/format";
import {
  exportReport,
  isPass,
  isStopped,
  outcomeKind,
  outcomeLabel,
  presets as fetchPresets,
  type PresetInfo,
  type Sample,
} from "@/lib/bridge";

export function TestingPage() {
  const {
    progress,
    report,
    errors,
    coverage,
    running,
    paused,
    starting,
    start,
    pause,
    resume,
    stop,
    settings,
    loadProfile,
    sensors,
    preview,
    notice,
    clearNotice,
  } = useApp();

  const [presetList, setPresetList] = useState<PresetInfo[]>([]);
  const samplesRef = useRef<Sample[]>([]);
  const [samples, setSamples] = useState<Sample[]>([]);

  useEffect(() => {
    void fetchPresets().then(setPresetList).catch(() => undefined);
  }, []);

  // The live timeline is built from progress events; a finished run brings
  // its own sampled timeline from the engine.
  useEffect(() => {
    if (!progress) {
      return;
    }
    if (progress.elapsed_ms === 0) {
      samplesRef.current = [];
      setSamples([]);
    }
    const last = samplesRef.current[samplesRef.current.length - 1];
    if (last && progress.elapsed_ms - last.t_ms < 500) {
      return;
    }
    const next = [
      ...samplesRef.current,
      {
        t_ms: progress.elapsed_ms,
        throughput_mbps: progress.throughput_mbps,
        coverage_percent: progress.coverage_percent,
        errors: progress.errors,
      },
    ].slice(-400);
    samplesRef.current = next;
    setSamples(next);
  }, [progress]);

  const active = running || starting;
  const coveragePercent = report ? report.coverage_percent : progress?.coverage_percent ?? 0;
  const errorCount = report ? report.errors_total : progress?.errors ?? 0;
  const elapsed = report ? report.duration_ms : progress?.elapsed_ms ?? 0;
  const throughput = report ? report.throughput_avg_mbps : progress?.throughput_mbps ?? 0;
  const workers = report ? report.workers : progress?.workers ?? 0;
  const allocatedBytes = report ? report.bytes_allocated : progress?.bytes_total ?? 0;
  const pattern = progress?.pattern ?? null;
  const note = report?.note ?? progress?.note ?? null;
  const kernel = report?.kernel ?? progress?.kernel ?? null;
  const cacheBypass = report?.cache_bypass ?? progress?.cache_bypass ?? false;

  let tone: RingTone = "neutral";
  let ringLabel = "ready";
  let verdict: { text: string; tone: "neutral" | "ok" | "warn" | "danger"; icon: ReactNode } = {
    text: "No test running",
    tone: "neutral",
    icon: <CircleStop className="size-3.5" />,
  };

  if (report) {
    if (isPass(report.outcome)) {
      tone = "ok";
      ringLabel = "completed";
      verdict = {
        text: "Completed — every iteration finished with no mismatch",
        tone: "ok",
        icon: <CircleCheck className="size-3.5" />,
      };
    } else if (outcomeKind(report.outcome) === "errors_found") {
      tone = "danger";
      ringLabel = "errors found";
      verdict = {
        text: `Stopped on mismatches — ${report.errors_total} found`,
        tone: "danger",
        icon: <AlertTriangle className="size-3.5" />,
      };
    } else if (isStopped(report.outcome)) {
      tone = "warn";
      ringLabel = "stopped";
      verdict = {
        text: `${outcomeLabel(report.outcome)} — not a pass: the run did not finish its iterations`,
        tone: "warn",
        icon: <CircleStop className="size-3.5" />,
      };
    } else {
      tone = "danger";
      ringLabel = "failed";
      verdict = {
        text: "The run could not start or failed internally",
        tone: "danger",
        icon: <AlertTriangle className="size-3.5" />,
      };
    }
  } else if (progress) {
    if (progress.state === "paused") {
      tone = "warn";
      ringLabel = "paused";
      verdict = {
        text: "Paused — buffers are held, verification is suspended",
        tone: "warn",
        icon: <Pause className="size-3.5" />,
      };
    } else if (progress.errors > 0) {
      tone = "danger";
      ringLabel = "errors found";
      verdict = {
        text: `${progress.errors} mismatch${progress.errors === 1 ? "" : "es"} so far`,
        tone: "danger",
        icon: <AlertTriangle className="size-3.5" />,
      };
    } else {
      tone = "running";
      ringLabel = "verifying";
      verdict = {
        text: "Running — every page counts only after it was read back and compared",
        tone: "neutral",
        icon: <Play className="size-3.5" />,
      };
    }
  }

  const timeline = report && report.samples.length > 0 ? report.samples : samples;

  return (
    <div className="space-y-3 animate-fade-in">
      <header className="flex flex-wrap items-center gap-2">
        <div>
          <h1 className="text-[15px] font-medium tracking-tight">Memory test</h1>
          <p className="text-2xs text-muted-foreground">
            Real allocation, write, read and compare — coverage counts pages that were verified.
          </p>
        </div>

        <div className="ml-auto flex items-center gap-2">
          <Select
            value={settings.profile}
            onValueChange={(value) => void loadProfile(value)}
            disabled={active}
          >
            <SelectTrigger className="w-[168px]">
              <SelectValue placeholder="Profile" />
            </SelectTrigger>
            <SelectContent>
              {presetList.map((preset) => (
                <SelectItem key={preset.id} value={preset.id}>
                  {preset.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>

          {!active ? (
            <Button onClick={() => void start()} disabled={starting}>
              <Play />
              {report || progress ? "Start again" : "Start test"}
            </Button>
          ) : null}
          {active && !paused ? (
            <Button variant="secondary" onClick={() => void pause()}>
              <Pause />
              Pause
            </Button>
          ) : null}
          {active && paused ? (
            <Button variant="secondary" onClick={() => void resume()}>
              <Play />
              Resume
            </Button>
          ) : null}
          {active ? (
            <Button variant="danger" onClick={() => void stop()}>
              <Square />
              Stop
            </Button>
          ) : null}
        </div>
      </header>

      {preview ? (
        <div className="rounded-md border border-warn/30 bg-warn/5 px-3 py-2 text-[12px] text-warn">
          Preview mode: the Rust engine is not running, so these figures are
          illustrative and no memory is being tested. Run the desktop app for a
          real test.
        </div>
      ) : null}

      {notice ? (
        <div className="flex items-start gap-2 rounded-md border border-danger/30 bg-danger/5 px-3 py-2 text-[12px] text-danger">
          <AlertTriangle className="mt-0.5 size-3.5 shrink-0" />
          <span className="flex-1 break-words">{notice}</span>
          <button className="text-2xs underline" onClick={clearNotice}>
            dismiss
          </button>
        </div>
      ) : null}

      <section className="panel">
        <div className="flex flex-col gap-4 p-4 sm:flex-row sm:items-center">
          <CoverageRing
            value={coveragePercent}
            tone={tone}
            label={ringLabel}
            caption={
              active
                ? pattern
                  ? pattern.replace(/_/g, " ")
                  : undefined
                : report
                  ? "verified share of the allocation"
                  : undefined
            }
          />

          <div className="min-w-0 flex-1 space-y-3">
            <div
              className={`flex items-center gap-2 rounded-md border px-3 py-2 text-[12.5px] ${
                verdict.tone === "ok"
                  ? "border-ok/30 bg-ok/5 text-ok"
                  : verdict.tone === "danger"
                    ? "border-danger/30 bg-danger/5 text-danger"
                    : verdict.tone === "warn"
                      ? "border-warn/30 bg-warn/5 text-warn"
                      : "border-border/70 bg-elevated/50 text-muted-foreground"
              }`}
            >
              {verdict.icon}
              <span className="min-w-0 flex-1">{verdict.text}</span>
              {report ? (
                <Badge
                  variant={
                    isPass(report.outcome)
                      ? "ok"
                      : outcomeKind(report.outcome) === "errors_found"
                        ? "danger"
                        : "warn"
                  }
                >
                  {outcomeLabel(report.outcome)}
                </Badge>
              ) : null}
            </div>

            <div className="grid grid-cols-2 gap-2 lg:grid-cols-3">
              <StatTile
                label="Allocation"
                value={allocatedBytes > 0 ? formatMiB(allocatedBytes / (1024 * 1024)) : "—"}
                hint={workers > 0 ? `${workers} worker${workers === 1 ? "" : "s"}` : undefined}
              />
              <StatTile label="Duration" value={formatDuration(elapsed)} hint={report ? "final" : "elapsed"} />
              <StatTile
                label="Throughput"
                value={formatThroughput(throughput)}
                hint={report ? `avg · max ${formatThroughput(report.throughput_max_mbps)}` : "average since start"}
              />
              <StatTile
                label="Coverage"
                value={formatPercent(coveragePercent)}
                tone={coveragePercent >= 100 ? "ok" : "accent"}
                hint="pages verified at least once"
              />
              <StatTile
                label="Errors"
                value={String(errorCount)}
                tone={errorCount > 0 ? "danger" : "default"}
                hint={errorCount > 0 ? "mismatches recorded" : "no mismatch"}
              />
              <StatTile
                label="Pattern"
                value={pattern ? pattern.replace(/_/g, " ") : report ? "finished" : "—"}
                hint={kernel ? `${kernel} kernel` : undefined}
              />
            </div>
          </div>
        </div>
      </section>

      <CoverageHeatmap
        snapshot={coverage}
        errors={report ? report.errors : errors}
      />

      <div className="grid gap-3 lg:grid-cols-[1.4fr_1fr]">
        <section className="panel">
          <header className="flex items-center justify-between border-b border-border/70 px-4 py-2.5">
            <span className="text-[11px] font-medium uppercase tracking-[0.14em] text-muted-foreground">
              Throughput over time
            </span>
            <span className="text-2xs text-muted-foreground">
              {report
                ? `min ${formatThroughput(report.throughput_min_mbps)} · max ${formatThroughput(report.throughput_max_mbps)}`
                : "MiB verified per second"}
            </span>
          </header>
          <div className="p-3">
            <ThroughputChart samples={timeline} showCoverage />
          </div>
        </section>

        <section className="panel">
          <header className="border-b border-border/70 px-4 py-2.5">
            <span className="text-[11px] font-medium uppercase tracking-[0.14em] text-muted-foreground">
              This run
            </span>
          </header>
          <dl className="grid grid-cols-2 gap-x-4 gap-y-2 px-4 py-3 text-[12px]">
            <Row label="Memory" value={configSummary(settings.config)} />
            <Row
              label="Instruction set"
              value={kernel ? `${kernel}${settings.config.instruction_set === "auto" ? " (auto)" : ""}` : settings.config.instruction_set}
            />
            <Row label="Cache mode" value={cacheBypass ? "bypass (best effort)" : "normal"} />
            <Row
              label="Stop condition"
              value={
                settings.config.stop.max_duration_secs
                  ? `${Math.round(settings.config.stop.max_duration_secs / 60)} min`
                  : settings.config.stop.target_coverage
                    ? `${settings.config.stop.target_coverage}% coverage`
                    : "iterations"
              }
            />
            <Row
              label="Patterns"
              value={`${settings.config.sequence.length} × ${settings.config.iterations} pass${settings.config.iterations === 1 ? "" : "es"}`}
            />
            <Row
              label="Seed"
              value={`${settings.config.rng} · 0x${settings.config.seed.toString(16).slice(0, 8)}…`}
            />
          </dl>
          {note ? (
            <div className="border-t border-border/70 px-4 py-2 text-2xs leading-relaxed text-warn/90">
              {note}
            </div>
          ) : null}
        </section>
      </div>

      {settings.hwinfo && sensors ? (
        <section className="panel">
          <header className="flex items-center gap-2 border-b border-border/70 px-4 py-2.5">
            <Thermometer className="size-3.5 text-muted-foreground" />
            <span className="text-[11px] font-medium uppercase tracking-[0.14em] text-muted-foreground">
              Sensors — HWiNFO
            </span>
            <span className="ml-auto text-2xs text-muted-foreground/70">
              read from HWiNFO's shared memory; fields HWiNFO does not publish stay blank
            </span>
          </header>
          <div className="grid grid-cols-2 gap-2 p-3 sm:grid-cols-4">
            <StatTile
              label="CPU temperature"
              value={sensors.cpu_temperature_c !== null ? `${sensors.cpu_temperature_c.toFixed(1)} °C` : "—"}
            />
            <StatTile
              label="CPU package power"
              value={sensors.cpu_package_power_w !== null ? `${sensors.cpu_package_power_w.toFixed(1)} W` : "—"}
            />
            <StatTile
              label="CPU clock"
              value={sensors.cpu_clock_mhz !== null ? `${Math.round(sensors.cpu_clock_mhz)} MHz` : "—"}
            />
            <StatTile
              label="DRAM temperature"
              value={sensors.dram_temperature_c !== null ? `${sensors.dram_temperature_c.toFixed(1)} °C` : "—"}
            />
          </div>
        </section>
      ) : null}

      <ErrorLog
        errors={report ? report.errors : errors}
        total={errorCount}
        truncated={report?.errors_truncated ?? false}
        onExport={report ? (format) => void exportReport(format, null) : undefined}
      />

      <p className="flex items-center gap-1.5 text-2xs text-muted-foreground/70">
        <RotateCcw className="size-3" />
        Coverage is the share of 4 KiB pages verified at least once. 100% coverage
        of one pass is not a proof of fault-free memory — it is one full read-back.
      </p>
    </div>
  );
}

function Row({ label, value }: { label: string; value: string }) {
  return (
    <div className="min-w-0">
      <dt className="text-2xs uppercase tracking-[0.1em] text-muted-foreground/70">
        {label}
      </dt>
      <dd className="truncate capitalize text-foreground">{value}</dd>
    </div>
  );
}

function configSummary(config: {
  memory: { mode: string; megabytes?: number; percent?: number };
  workers: { mode: string; threads?: number };
}): string {
  const memory =
    config.memory.mode === "megabytes"
      ? `${config.memory.megabytes} MiB`
      : config.memory.mode === "percent"
        ? `${config.memory.percent}% of available`
        : "automatic";
  const workers =
    config.workers.mode === "manual" ? `${config.workers.threads} threads` : "auto threads";
  return `${memory} · ${workers}`;
}
