import type { ComponentType } from "react";
import { Activity, Gauge, History, Info, Settings2 } from "lucide-react";
import { cn } from "@/lib/utils";
import { useApp, type Page } from "@/lib/app";
import { Badge } from "@/components/ui/badge";

const items: { id: Page; label: string; icon: ComponentType<{ className?: string }> }[] = [
  { id: "testing", label: "Testing", icon: Activity },
  { id: "benchmark", label: "Benchmark", icon: Gauge },
  { id: "history", label: "History", icon: History },
  { id: "settings", label: "Settings", icon: Settings2 },
  { id: "about", label: "About", icon: Info },
];

export function Sidebar() {
  const { page, setPage, running, preview, system } = useApp();

  return (
    <aside className="flex h-full w-[196px] shrink-0 flex-col border-r border-border/70 bg-surface/60">
      <div className="flex items-center gap-2 px-4 pb-3 pt-4">
        <div className="flex size-6 items-center justify-center rounded-md border border-accent/30 bg-accent/10">
          <div className="flex gap-[2px]">
            <span className="h-2.5 w-[2px] rounded-full bg-accent" />
            <span className="h-2.5 w-[2px] rounded-full bg-accent" />
            <span className="h-2.5 w-[2px] rounded-full bg-accent" />
          </div>
        </div>
        <div className="leading-tight">
          <div className="text-[13px] font-semibold tracking-tight">RAMTest</div>
          <div className="text-2xs text-muted-foreground">
            memory verifier
          </div>
        </div>
      </div>

      <nav className="flex flex-col gap-0.5 px-2 py-2">
        {items.map((item) => {
          const Icon = item.icon;
          const active = page === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => setPage(item.id)}
              className={cn(
                "flex items-center gap-2 rounded-md px-2.5 py-1.5 text-[13px] transition-colors",
                active
                  ? "bg-elevated text-foreground"
                  : "text-muted-foreground hover:bg-elevated/60 hover:text-foreground",
              )}
            >
              <Icon className={cn("size-3.5", active ? "text-accent" : "")} />
              {item.label}
              {item.id === "testing" && running ? (
                <span className="ml-auto size-1.5 rounded-full bg-accent animate-pulse-soft" />
              ) : null}
            </button>
          );
        })}
      </nav>

      <div className="mt-auto space-y-2 px-3 pb-3 pt-2">
        {preview ? (
          <Badge variant="warn" className="w-full justify-center">
            Preview — engine off
          </Badge>
        ) : null}
        {system ? (
          <div className="space-y-1 rounded-md border border-border/70 bg-background/40 px-2.5 py-2">
            <div className="truncate text-2xs text-muted-foreground" title={system.cpu.brand}>
              {system.cpu.brand}
            </div>
            <div className="tabular text-2xs text-muted-foreground/80">
              {system.memory_available_mib >> 10} GiB free of {system.memory_total_mib >> 10} GiB
            </div>
            <div className="tabular text-2xs text-muted-foreground/60">
              {system.logical_cpus} logical CPUs
            </div>
          </div>
        ) : null}
      </div>
    </aside>
  );
}
