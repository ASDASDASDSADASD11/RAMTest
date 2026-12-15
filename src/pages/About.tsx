import { useEffect, useState, type ReactNode } from "react";
import { Cpu, Database, FolderOpen, Info, ShieldCheck } from "lucide-react";
import { useApp } from "@/lib/app";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { openDataDir, type SystemInfo } from "@/lib/bridge";
import { systemInfo } from "@/lib/bridge";

export function AboutPage() {
  const { system, preview } = useApp();
  const [info, setInfo] = useState<SystemInfo | null>(system);
  const [folder, setFolder] = useState<string | null>(null);

  useEffect(() => {
    void systemInfo()
      .then(setInfo)
      .catch(() => undefined);
  }, []);

  const openFolder = async () => {
    try {
      setFolder(await openDataDir());
    } catch {
      setFolder(null);
    }
  };

  return (
    <div className="space-y-3 animate-fade-in">
      <header>
        <h1 className="text-[15px] font-medium tracking-tight">About RAMTest</h1>
        <p className="text-2xs text-muted-foreground">
          A memory stress tester that shows what it actually verified.
        </p>
      </header>

      <div className="grid gap-3 lg:grid-cols-2">
        <section className="panel">
          <SectionTitle icon={<Info className="size-3.5" />}>What it does</SectionTitle>
          <div className="space-y-2 p-4 text-[12.5px] leading-relaxed text-muted-foreground">
            <p>
              RAMTest allocates a block of physical memory, writes patterns
              into it, reads every word back and compares. Each mismatch is
              counted and recorded with the address, the expected and the
              actual value, the worker, the pattern and the coverage at that
              moment.
            </p>
            <p>
              <span className="text-foreground">Coverage</span> is the share of
              4 KiB pages that were read back and compared at least once since
              the run started. A page is marked only after a verification, never
              after a write. Patterns walk the whole allocation — strided
              blocks, walking bits, carry chains, address-dependent data — so
              coverage cannot be earned by re-testing a cache-sized corner.
            </p>
            <p>
              A finished run with no mismatch is the absence of an error during
              that run, not a proof that the memory is faultless. A run that was
              stopped, or hit a limit, is never shown as a pass.
            </p>
          </div>
        </section>

        <section className="panel">
          <SectionTitle icon={<ShieldCheck className="size-3.5" />}>When a mismatch appears</SectionTitle>
          <div className="space-y-2 p-4 text-[12.5px] leading-relaxed text-muted-foreground">
            <p>
              A mismatch means one word did not read back as it was written.
              The cause can be a memory module, the memory controller, the CPU
              cache, the bus, a memory profile (XMP/EXPO), an unstable
              overclock, a driver or heat. A test cannot tell these apart and
              this app never names a faulty module.
            </p>
            <p>
              The XOR column shows which bits differed: a single bit points at
              one data line, several bits at a wider path. That narrows the
              search; it does not diagnose the part.
            </p>
            <p>
              Before trusting a single error, run again with the same seed and
              pattern, then with another memory amount and thread count. A
              reproducible address is a stronger signal than one that moves.
            </p>
          </div>
        </section>

        <section className="panel">
          <SectionTitle icon={<Cpu className="size-3.5" />}>This machine</SectionTitle>
          <div className="space-y-1.5 p-4 text-[12px]">
            {info ? (
              <>
                <Row label="CPU" value={info.cpu.brand} />
                <Row label="Architecture" value={info.cpu.arch} />
                <Row label="Logical CPUs" value={String(info.cpu.logical_cpus)} />
                <Row
                  label="Instruction sets"
                  value={[
                    info.cpu.sse2 ? "SSE2" : null,
                    info.cpu.avx ? "AVX" : null,
                    info.cpu.avx2 ? "AVX2" : null,
                    info.cpu.avx512 ? "AVX-512" : null,
                  ]
                    .filter(Boolean)
                    .join(" · ") || "scalar only"}
                />
                <Row
                  label="Cache bypass"
                  value={info.cpu.streaming ? "available (best effort)" : "not available"}
                />
                <Row
                  label="Memory"
                  value={`${info.memory_total_mib >> 10} GiB total · ${info.memory_available_mib >> 10} GiB available`}
                />
                <Row label="HWiNFO sensors" value={info.sensors_available ? "publishing" : "not publishing"} />
              </>
            ) : (
              <p className="text-muted-foreground">Reading system information…</p>
            )}
          </div>
        </section>

        <section className="panel">
          <SectionTitle icon={<Database className="size-3.5" />}>Data and build</SectionTitle>
          <div className="space-y-1.5 p-4 text-[12px]">
            <Row label="Engine version" value={info?.engine_version ?? "—"} />
            <Row label="App version" value="0.1.0" />
            <Row label="Data folder" value={info?.data_dir ?? "—"} />
            <Row label="Stored runs" value={info ? String(info.history_count) : "—"} />
            <Row label="Network" value="none — no account, no cloud, no telemetry" />
            <div className="pt-2">
              <Button variant="secondary" size="sm" onClick={() => void openFolder()}>
                <FolderOpen />
                Open data folder
              </Button>
              {folder ? (
                <p className="mt-1.5 text-2xs text-muted-foreground">{folder}</p>
              ) : null}
            </div>
          </div>
        </section>
      </div>

      {preview ? (
        <Badge variant="warn">Preview — the Rust engine is not running</Badge>
      ) : null}

      <p className="text-2xs leading-relaxed text-muted-foreground/70">
        Built with Tauri 2 and Rust, with a React interface. The engine is a
        separate crate with no UI dependency, so every pattern and every
        failure path is unit tested on any platform.
      </p>
    </div>
  );
}

function SectionTitle({ icon, children }: { icon: ReactNode; children: ReactNode }) {
  return (
    <header className="flex items-center gap-2 border-b border-border/70 px-4 py-2.5">
      <span className="text-muted-foreground">{icon}</span>
      <span className="text-[11px] font-medium uppercase tracking-[0.14em] text-muted-foreground">
        {children}
      </span>
    </header>
  );
}

function Row({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-baseline justify-between gap-4">
      <span className="text-2xs uppercase tracking-[0.1em] text-muted-foreground/70">{label}</span>
      <span className="min-w-0 truncate text-right text-foreground">{value}</span>
    </div>
  );
}
