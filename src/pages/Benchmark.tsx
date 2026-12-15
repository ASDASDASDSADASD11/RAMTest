import { useEffect, useMemo, useState } from "react";
import {
  Bar,
  BarChart,
  CartesianGrid,
  Legend,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";
import { Gauge, Play, Trash2 } from "lucide-react";
import { StatTile } from "@/components/StatTile";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { runBenchmark, type BenchResult } from "@/lib/bridge";
import { formatMiB, formatTimestamp } from "@/lib/format";

interface StoredBench {
  at: number;
  bytes: number;
  result: BenchResult;
}

const STORAGE_KEY = "ramtest.benchmark.history";

function loadHistory(): StoredBench[] {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw) as StoredBench[];
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

export function BenchmarkPage() {
  const [mib, setMib] = useState(256);
  const [passes, setPasses] = useState(3);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<BenchResult | null>(null);
  const [runs, setRuns] = useState<StoredBench[]>(() => loadHistory());

  useEffect(() => {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(runs.slice(0, 12)));
  }, [runs]);

  const run = async () => {
    setBusy(true);
    setError(null);
    try {
      const bytes = Math.max(64, Math.min(4096, mib)) * 1024 * 1024;
      const measured = await runBenchmark({ bytes, threads: 1, passes });
      setResult(measured);
      setRuns((list) => [{ at: Date.now(), bytes, result: measured }, ...list].slice(0, 12));
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
    }
  };

  const chartData = useMemo(
    () =>
      runs
        .slice(0, 8)
        .map((entry, index) => ({
          name: `#${runs.length - index}`,
          write: Math.round(entry.result.write_mbps),
          read: Math.round(entry.result.read_mbps),
          copy: Math.round(entry.result.copy_mbps),
        }))
        .reverse(),
    [runs],
  );

  return (
    <div className="space-y-3 animate-fade-in">
      <header className="flex flex-wrap items-end gap-2">
        <div>
          <h1 className="flex items-center gap-2 text-[15px] font-medium tracking-tight">
            Benchmark
            <Badge variant="warn">synthetic</Badge>
          </h1>
          <p className="text-2xs text-muted-foreground">
            Bandwidth and latency of this machine right now — not a stress test,
            and not a memory check.
          </p>
        </div>
      </header>

      <section className="panel">
        <div className="flex flex-wrap items-end gap-4 p-4">
          <div className="space-y-1.5">
            <Label htmlFor="bench-size">Buffer (MiB)</Label>
            <Input
              id="bench-size"
              type="number"
              min={64}
              max={4096}
              value={mib}
              onChange={(event) => setMib(Number(event.target.value) || 64)}
              className="w-[120px]"
            />
          </div>
          <div className="space-y-1.5">
            <Label htmlFor="bench-passes">Passes</Label>
            <Input
              id="bench-passes"
              type="number"
              min={1}
              max={10}
              value={passes}
              onChange={(event) => setPasses(Number(event.target.value) || 1)}
              className="w-[96px]"
            />
          </div>
          <Button onClick={() => void run()} disabled={busy}>
            <Play />
            {busy ? "Measuring…" : "Run benchmark"}
          </Button>
          {runs.length > 0 ? (
            <Button variant="ghost" onClick={() => setRuns([])} className="ml-auto">
              <Trash2 />
              Clear comparison
            </Button>
          ) : null}
        </div>
        {error ? (
          <p className="border-t border-danger/30 px-4 py-2 text-[12px] text-danger">{error}</p>
        ) : null}
      </section>

      {result ? (
        <section className="grid grid-cols-2 gap-2 lg:grid-cols-4">
          <StatTile label="Write" value={`${result.write_mbps.toFixed(0)} MiB/s`} hint="fill the buffer" tone="accent" />
          <StatTile label="Read" value={`${result.read_mbps.toFixed(0)} MiB/s`} hint="sum every word" tone="accent" />
          <StatTile label="Copy" value={`${result.copy_mbps.toFixed(0)} MiB/s`} hint="read one buffer, write another" tone="accent" />
          <StatTile label="Latency" value={`${result.latency_ns.toFixed(1)} ns`} hint="dependent-load chain" />
        </section>
      ) : null}

      {result ? (
        <p className="text-2xs leading-relaxed text-muted-foreground/80">
          {result.note} · {formatMiB(result.bytes / (1024 * 1024))} buffer
        </p>
      ) : null}

      <section className="panel">
        <header className="flex items-center justify-between border-b border-border/70 px-4 py-2.5">
          <span className="flex items-center gap-2 text-[11px] font-medium uppercase tracking-[0.14em] text-muted-foreground">
            <Gauge className="size-3.5" />
            Comparison with previous runs
          </span>
          <span className="text-2xs text-muted-foreground">MiB/s · synthetic</span>
        </header>
        <div className="p-3">
          {chartData.length === 0 ? (
            <p className="py-6 text-center text-[12px] text-muted-foreground">
              Run the benchmark to build a comparison.
            </p>
          ) : (
            <>
              <div className="h-[200px]">
                <ResponsiveContainer width="100%" height="100%">
                  <BarChart data={chartData} margin={{ top: 6, right: 8, bottom: 0, left: -14 }}>
                    <CartesianGrid stroke="hsl(var(--border))" strokeOpacity={0.5} vertical={false} />
                    <XAxis dataKey="name" tick={{ fill: "hsl(var(--muted-foreground))", fontSize: 10 }} tickLine={false} axisLine={false} />
                    <YAxis tick={{ fill: "hsl(var(--muted-foreground))", fontSize: 10 }} tickLine={false} axisLine={false} width={48} />
                    <Tooltip
                      contentStyle={{
                        background: "hsl(var(--elevated))",
                        border: "1px solid hsl(var(--border))",
                        borderRadius: 8,
                        fontSize: 11,
                      }}
                    />
                    <Legend wrapperStyle={{ fontSize: 11 }} />
                    <Bar dataKey="write" name="Write" fill="hsl(var(--accent))" radius={[2, 2, 0, 0]} />
                    <Bar dataKey="read" name="Read" fill="hsl(var(--ok))" radius={[2, 2, 0, 0]} />
                    <Bar dataKey="copy" name="Copy" fill="hsl(var(--muted-foreground))" radius={[2, 2, 0, 0]} />
                  </BarChart>
                </ResponsiveContainer>
              </div>

              <div className="mt-3 overflow-hidden rounded-md border border-border/70">
                <table className="w-full text-[12px]">
                  <thead className="bg-elevated/60 text-2xs uppercase tracking-[0.08em] text-muted-foreground">
                    <tr>
                      <th className="px-3 py-1.5 text-left font-medium">When</th>
                      <th className="px-3 py-1.5 text-right font-medium">Buffer</th>
                      <th className="px-3 py-1.5 text-right font-medium">Write</th>
                      <th className="px-3 py-1.5 text-right font-medium">Read</th>
                      <th className="px-3 py-1.5 text-right font-medium">Copy</th>
                      <th className="px-3 py-1.5 text-right font-medium">Latency</th>
                    </tr>
                  </thead>
                  <tbody>
                    {runs.slice(0, 8).map((entry) => (
                      <tr key={entry.at} className="border-t border-border/50 tabular">
                        <td className="px-3 py-1.5 text-muted-foreground">{formatTimestamp(entry.at)}</td>
                        <td className="px-3 py-1.5 text-right">{formatMiB(entry.bytes / (1024 * 1024))}</td>
                        <td className="px-3 py-1.5 text-right">{entry.result.write_mbps.toFixed(0)}</td>
                        <td className="px-3 py-1.5 text-right">{entry.result.read_mbps.toFixed(0)}</td>
                        <td className="px-3 py-1.5 text-right">{entry.result.copy_mbps.toFixed(0)}</td>
                        <td className="px-3 py-1.5 text-right">{entry.result.latency_ns.toFixed(1)} ns</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </>
          )}
        </div>
      </section>
    </div>
  );
}
