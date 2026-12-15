import { useEffect, useState } from "react";
import { Download, Play, Trash2, GitCompare } from "lucide-react";
import { useApp } from "@/lib/app";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { ErrorLog } from "@/components/ErrorLog";
import {
  exportHistory,
  exportReport,
  historyClear,
  historyDelete,
  historyList,
  historyLoad,
  isPass,
  isStopped,
  outcomeKind,
  outcomeLabel,
  type RunReport,
  type RunSummary,
} from "@/lib/bridge";
import {
  formatDuration,
  formatMiB,
  formatPercent,
  formatThroughput,
  formatTimestamp,
} from "@/lib/format";

export function HistoryPage() {
  const { setConfig, setPage } = useApp();
  const [runs, setRuns] = useState<RunSummary[]>([]);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [report, setReport] = useState<RunReport | null>(null);
  const [compareId, setCompareId] = useState<number | null>(null);
  const [compareReport, setCompareReport] = useState<RunReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [status, setStatus] = useState<string | null>(null);

  const reload = async () => {
    try {
      setRuns(await historyList(200));
    } catch (reason) {
      setError(String(reason));
    }
  };

  useEffect(() => {
    void reload();
  }, []);

  const select = async (id: number) => {
    setSelectedId(id);
    setError(null);
    try {
      setReport(await historyLoad(id));
    } catch (reason) {
      setError(String(reason));
    }
  };

  const selectCompare = async (value: string) => {
    const id = Number(value);
    setCompareId(id);
    try {
      setCompareReport(await historyLoad(id));
    } catch (reason) {
      setError(String(reason));
    }
  };

  const remove = async (id: number) => {
    try {
      await historyDelete(id);
      if (selectedId === id) {
        setSelectedId(null);
        setReport(null);
      }
      if (compareId === id) {
        setCompareId(null);
        setCompareReport(null);
      }
      await reload();
    } catch (reason) {
      setError(String(reason));
    }
  };

  const clearAll = async () => {
    try {
      const count = await historyClear();
      setStatus(`Removed ${count} stored run${count === 1 ? "" : "s"}.`);
      setSelectedId(null);
      setReport(null);
      setCompareId(null);
      setCompareReport(null);
      await reload();
    } catch (reason) {
      setError(String(reason));
    }
  };

  const replay = (source: RunReport) => {
    setConfig(source.config);
    setPage("testing");
  };

  const exportRun = async (format: "csv" | "json", id: number | null) => {
    try {
      const path = await exportReport(format, id);
      setStatus(path ? `Exported to ${path}` : "Export is only available in the desktop app.");
    } catch (reason) {
      setError(String(reason));
    }
  };

  return (
    <div className="space-y-3 animate-fade-in">
      <header className="flex flex-wrap items-end gap-2">
        <div>
          <h1 className="text-[15px] font-medium tracking-tight">History</h1>
          <p className="text-2xs text-muted-foreground">
            Every finished run is stored locally in SQLite, with the full report for replay.
          </p>
        </div>
        <div className="ml-auto flex items-center gap-1.5">
          <Button variant="ghost" size="sm" onClick={() => void exportHistory("csv")}>
            <Download />
            History CSV
          </Button>
          <Button variant="ghost" size="sm" onClick={() => void exportHistory("json")}>
            <Download />
            History JSON
          </Button>
          <Button variant="ghost" size="sm" onClick={() => void clearAll()} disabled={runs.length === 0}>
            <Trash2 />
            Clear all
          </Button>
        </div>
      </header>

      {error ? (
        <div className="rounded-md border border-danger/30 bg-danger/5 px-3 py-2 text-[12px] text-danger">
          {error}
        </div>
      ) : null}
      {status ? (
        <div className="rounded-md border border-border/70 bg-elevated/50 px-3 py-2 text-[12px] text-muted-foreground">
          {status}
        </div>
      ) : null}

      <section className="panel overflow-hidden">
        {runs.length === 0 ? (
          <p className="px-4 py-8 text-center text-[12px] text-muted-foreground">
            No runs stored yet. Finish a test and it will appear here.
          </p>
        ) : (
          <div className="max-h-[320px] overflow-auto">
            <table className="w-full text-[12px]">
              <thead className="sticky top-0 bg-elevated/90 text-2xs uppercase tracking-[0.08em] text-muted-foreground backdrop-blur">
                <tr>
                  <th className="px-3 py-2 text-left font-medium">Started</th>
                  <th className="px-3 py-2 text-left font-medium">Profile</th>
                  <th className="px-3 py-2 text-left font-medium">Outcome</th>
                  <th className="px-3 py-2 text-right font-medium">Duration</th>
                  <th className="px-3 py-2 text-right font-medium">Memory</th>
                  <th className="px-3 py-2 text-right font-medium">Coverage</th>
                  <th className="px-3 py-2 text-right font-medium">Errors</th>
                  <th className="px-3 py-2 text-right font-medium">Kernel</th>
                  <th className="px-3 py-2" />
                </tr>
              </thead>
              <tbody>
                {runs.map((run) => (
                  <tr
                    key={run.id}
                    onClick={() => void select(run.id)}
                    className={`cursor-pointer border-t border-border/50 tabular transition-colors ${
                      selectedId === run.id ? "bg-accent/5" : "hover:bg-elevated/40"
                    }`}
                  >
                    <td className="px-3 py-1.5 text-muted-foreground">{formatTimestamp(run.started_at_ms)}</td>
                    <td className="px-3 py-1.5 capitalize">{run.profile}</td>
                    <td className="px-3 py-1.5">
                      <Badge
                        variant={
                          isPass(run.outcome)
                            ? "ok"
                            : outcomeKind(run.outcome) === "errors_found"
                              ? "danger"
                              : isStopped(run.outcome)
                                ? "warn"
                                : "danger"
                        }
                      >
                        {outcomeLabel(run.outcome)}
                      </Badge>
                    </td>
                    <td className="px-3 py-1.5 text-right">{formatDuration(run.duration_ms)}</td>
                    <td className="px-3 py-1.5 text-right">{formatMiB(run.bytes_allocated / (1024 * 1024))}</td>
                    <td className="px-3 py-1.5 text-right">{formatPercent(run.coverage_percent)}</td>
                    <td className={`px-3 py-1.5 text-right ${run.errors_total > 0 ? "text-danger" : ""}`}>
                      {run.errors_total}
                    </td>
                    <td className="px-3 py-1.5 text-right text-muted-foreground">{run.kernel}</td>
                    <td className="px-3 py-1.5 text-right">
                      <Button
                        variant="ghost"
                        size="icon"
                        className="size-6"
                        onClick={(event) => {
                          event.stopPropagation();
                          void remove(run.id);
                        }}
                        aria-label="Delete run"
                      >
                        <Trash2 />
                      </Button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>

      {report ? (
        <>
          <section className="panel">
            <header className="flex flex-wrap items-center gap-2 border-b border-border/70 px-4 py-2.5">
              <span className="text-[11px] font-medium uppercase tracking-[0.14em] text-muted-foreground">
                Run #{selectedId}
              </span>
              <Badge variant={isPass(report.outcome) ? "ok" : outcomeKind(report.outcome) === "errors_found" ? "danger" : "warn"}>
                {outcomeLabel(report.outcome)}
              </Badge>
              <div className="ml-auto flex items-center gap-1.5">
                <Button variant="secondary" size="sm" onClick={() => replay(report)}>
                  <Play />
                  Replay configuration
                </Button>
                <Button variant="ghost" size="sm" onClick={() => void exportRun("csv", selectedId)}>
                  <Download />
                  CSV
                </Button>
                <Button variant="ghost" size="sm" onClick={() => void exportRun("json", selectedId)}>
                  <Download />
                  JSON
                </Button>
              </div>
            </header>

            <div className="grid grid-cols-2 gap-x-6 gap-y-2 px-4 py-3 text-[12px] sm:grid-cols-4">
              <Field label="Started" value={formatTimestamp(report.started_at_ms)} />
              <Field label="Duration" value={formatDuration(report.duration_ms)} />
              <Field label="Allocation" value={formatMiB(report.bytes_allocated / (1024 * 1024))} />
              <Field label="Verified" value={formatMiB(report.bytes_verified / (1024 * 1024))} />
              <Field label="Coverage" value={formatPercent(report.coverage_percent)} />
              <Field label="Errors" value={String(report.errors_total)} />
              <Field label="Throughput avg" value={formatThroughput(report.throughput_avg_mbps)} />
              <Field
                label="Throughput min / max"
                value={`${formatThroughput(report.throughput_min_mbps)} / ${formatThroughput(report.throughput_max_mbps)}`}
              />
              <Field label="Threads" value={String(report.workers)} />
              <Field label="Kernel" value={report.kernel} />
              <Field label="Requested ISA" value={report.requested_isa} />
              <Field label="Cache bypass" value={report.cache_bypass ? "yes (best effort)" : "no"} />
              <Field label="Memory total" value={formatMiB(report.memory_total_mib)} />
              <Field label="Memory available" value={formatMiB(report.memory_available_mib)} />
              <Field
                label="Patterns"
                value={`${report.config.sequence.length} × ${report.config.iterations}`}
              />
              <Field label="Seed" value={`0x${report.config.seed.toString(16)}`} />
            </div>
            {report.note ? (
              <p className="border-t border-border/70 px-4 py-2 text-2xs text-warn/90">{report.note}</p>
            ) : null}
          </section>

          <section className="panel">
            <header className="flex flex-wrap items-center gap-2 border-b border-border/70 px-4 py-2.5">
              <span className="flex items-center gap-2 text-[11px] font-medium uppercase tracking-[0.14em] text-muted-foreground">
                <GitCompare className="size-3.5" />
                Compare
              </span>
              <Select
                value={compareId ? String(compareId) : undefined}
                onValueChange={(value) => void selectCompare(value)}
              >
                <SelectTrigger className="ml-auto w-[220px]">
                  <SelectValue placeholder="Choose another run" />
                </SelectTrigger>
                <SelectContent>
                  {runs
                    .filter((run) => run.id !== selectedId)
                    .map((run) => (
                      <SelectItem key={run.id} value={String(run.id)}>
                        #{run.id} · {formatTimestamp(run.started_at_ms)} · {outcomeLabel(run.outcome)}
                      </SelectItem>
                    ))}
                </SelectContent>
              </Select>
            </header>

            {compareReport ? (
              <div className="overflow-auto">
                <table className="w-full text-[12px]">
                  <thead className="bg-elevated/60 text-2xs uppercase tracking-[0.08em] text-muted-foreground">
                    <tr>
                      <th className="px-4 py-1.5 text-left font-medium">Field</th>
                      <th className="px-4 py-1.5 text-right font-medium">#{selectedId}</th>
                      <th className="px-4 py-1.5 text-right font-medium">#{compareId}</th>
                      <th className="px-4 py-1.5 text-right font-medium">Difference</th>
                    </tr>
                  </thead>
                  <tbody className="tabular">
                    <CompareRow label="Coverage" a={report.coverage_percent} b={compareReport.coverage_percent} format={formatPercent} />
                    <CompareRow label="Errors" a={report.errors_total} b={compareReport.errors_total} format={(value) => String(value)} invert />
                    <CompareRow label="Duration (s)" a={report.duration_ms / 1000} b={compareReport.duration_ms / 1000} format={(value) => value.toFixed(1)} />
                    <CompareRow label="Throughput avg (MiB/s)" a={report.throughput_avg_mbps} b={compareReport.throughput_avg_mbps} format={(value) => value.toFixed(0)} />
                    <CompareRow label="Allocation (MiB)" a={report.bytes_allocated / (1024 * 1024)} b={compareReport.bytes_allocated / (1024 * 1024)} format={(value) => value.toFixed(0)} />
                    <CompareRow label="Threads" a={report.workers} b={compareReport.workers} format={(value) => String(value)} />
                  </tbody>
                </table>
              </div>
            ) : (
              <p className="px-4 py-3 text-[12px] text-muted-foreground">
                Pick a second run to see the two side by side.
              </p>
            )}
          </section>

          <ErrorLog
            errors={report.errors}
            total={report.errors_total}
            truncated={report.errors_truncated}
            onExport={(format) => void exportRun(format, selectedId)}
          />
        </>
      ) : null}
    </div>
  );
}

function Field({ label, value }: { label: string; value: string }) {
  return (
    <div className="min-w-0">
      <div className="text-2xs uppercase tracking-[0.1em] text-muted-foreground/70">{label}</div>
      <div className="truncate capitalize text-foreground">{value}</div>
    </div>
  );
}

function CompareRow({
  label,
  a,
  b,
  format,
  invert = false,
}: {
  label: string;
  a: number;
  b: number;
  format: (value: number) => string;
  invert?: boolean;
}) {
  const delta = a - b;
  const good = invert ? delta < 0 : delta > 0;
  return (
    <tr className="border-t border-border/50">
      <td className="px-4 py-1.5 text-muted-foreground">{label}</td>
      <td className="px-4 py-1.5 text-right">{format(a)}</td>
      <td className="px-4 py-1.5 text-right">{format(b)}</td>
      <td
        className={`px-4 py-1.5 text-right ${
          delta === 0 ? "text-muted-foreground" : good ? "text-ok" : "text-warn"
        }`}
      >
        {delta === 0 ? "—" : `${delta > 0 ? "+" : "−"}${format(Math.abs(delta))}`}
      </td>
    </tr>
  );
}
