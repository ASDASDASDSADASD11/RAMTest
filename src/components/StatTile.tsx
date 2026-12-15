import { cn } from "@/lib/utils";

export function StatTile({
  label,
  value,
  hint,
  tone = "default",
  className,
}: {
  label: string;
  value: string;
  hint?: string;
  tone?: "default" | "accent" | "ok" | "warn" | "danger";
  className?: string;
}) {
  return (
    <div
      className={cn(
        "rounded-lg border border-border/70 bg-surface px-3 py-2.5",
        className,
      )}
    >
      <div className="text-2xs uppercase tracking-[0.12em] text-muted-foreground">
        {label}
      </div>
      <div
        className={cn(
          "mt-1 truncate text-[19px] font-medium leading-tight tabular",
          tone === "accent" && "text-accent",
          tone === "ok" && "text-ok",
          tone === "warn" && "text-warn",
          tone === "danger" && "text-danger",
        )}
      >
        {value}
      </div>
      {hint ? (
        <div className="mt-0.5 truncate text-2xs text-muted-foreground/80">{hint}</div>
      ) : null}
    </div>
  );
}
