import { cn } from "@/lib/utils";
import { formatPercent } from "@/lib/format";

export type RingTone = "neutral" | "running" | "warn" | "ok" | "danger";

export function CoverageRing({
  value,
  tone,
  label,
  caption,
  size = 208,
}: {
  value: number;
  tone: RingTone;
  label: string;
  caption?: string;
  size?: number;
}) {
  const stroke = 10;
  const radius = (size - stroke) / 2;
  const circumference = 2 * Math.PI * radius;
  const clamped = Math.max(0, Math.min(100, value));
  const offset = circumference * (1 - clamped / 100);

  const color =
    tone === "ok"
      ? "hsl(var(--ok))"
      : tone === "danger"
        ? "hsl(var(--danger))"
        : tone === "warn"
          ? "hsl(var(--warn))"
          : tone === "running"
            ? "hsl(var(--accent))"
            : "hsl(var(--muted-foreground))";

  return (
    <div className="relative shrink-0" style={{ width: size, height: size }}>
      <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} className="-rotate-90">
        <circle
          cx={size / 2}
          cy={size / 2}
          r={radius}
          fill="none"
          stroke="hsl(var(--muted))"
          strokeWidth={stroke}
        />
        <circle
          cx={size / 2}
          cy={size / 2}
          r={radius}
          fill="none"
          stroke={color}
          strokeWidth={stroke}
          strokeLinecap="round"
          strokeDasharray={circumference}
          strokeDashoffset={offset}
          style={{ transition: "stroke-dashoffset 400ms ease, stroke 200ms ease" }}
        />
      </svg>
      <div className="absolute inset-0 flex flex-col items-center justify-center">
        <div className="tabular text-[34px] font-medium leading-none tracking-tight">
          {formatPercent(clamped)}
        </div>
        <div className={cn("mt-1.5 text-2xs uppercase tracking-[0.16em] text-muted-foreground")}>
          {label}
        </div>
        {caption ? (
          <div className="mt-1 max-w-[150px] text-center text-2xs text-muted-foreground/80">
            {caption}
          </div>
        ) : null}
      </div>
    </div>
  );
}
