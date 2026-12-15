import {
  Area,
  AreaChart,
  CartesianGrid,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";
import type { Sample } from "@/lib/bridge";

export function ThroughputChart({
  samples,
  height = 168,
  showCoverage = false,
}: {
  samples: Sample[];
  height?: number;
  showCoverage?: boolean;
}) {
  if (samples.length === 0) {
    return (
      <div
        className="flex items-center justify-center rounded-md border border-dashed border-border/70 text-2xs text-muted-foreground"
        style={{ height }}
      >
        No samples yet
      </div>
    );
  }

  const data = samples.map((sample) => ({
    t: Math.round(sample.t_ms / 1000),
    throughput: Number(sample.throughput_mbps.toFixed(1)),
    coverage: Number(sample.coverage_percent.toFixed(1)),
  }));

  return (
    <div style={{ height }}>
      <ResponsiveContainer width="100%" height="100%">
        <AreaChart data={data} margin={{ top: 6, right: 6, bottom: 0, left: -18 }}>
          <CartesianGrid stroke="hsl(var(--border))" strokeOpacity={0.5} vertical={false} />
          <XAxis
            dataKey="t"
            tick={{ fill: "hsl(var(--muted-foreground))", fontSize: 10 }}
            tickLine={false}
            axisLine={false}
            tickFormatter={(value: number) => `${value}s`}
            minTickGap={32}
          />
          <YAxis
            tick={{ fill: "hsl(var(--muted-foreground))", fontSize: 10 }}
            tickLine={false}
            axisLine={false}
            width={48}
            tickFormatter={(value: number) => `${value}`}
          />
          <Tooltip
            contentStyle={{
              background: "hsl(var(--elevated))",
              border: "1px solid hsl(var(--border))",
              borderRadius: 8,
              fontSize: 11,
              color: "hsl(var(--foreground))",
            }}
            labelFormatter={(value) => `${value}s`}
            formatter={(value: number, name: string) => [
              name === "throughput" ? `${value} MiB/s` : `${value}%`,
              name === "throughput" ? "Throughput" : "Coverage",
            ]}
          />
          <Area
            type="monotone"
            dataKey="throughput"
            stroke="hsl(var(--accent))"
            strokeWidth={1.5}
            fill="hsl(var(--accent) / 0.10)"
            isAnimationActive={false}
          />
          {showCoverage ? (
            <Area
              type="monotone"
              dataKey="coverage"
              stroke="hsl(var(--ok))"
              strokeWidth={1.2}
              fill="transparent"
              isAnimationActive={false}
            />
          ) : null}
        </AreaChart>
      </ResponsiveContainer>
    </div>
  );
}
