import { useEffect, useState, type ReactNode } from "react";
import { Save } from "lucide-react";
import { useApp } from "@/lib/app";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  algorithms as fetchAlgorithms,
  saveCustomProfile,
  type Affinity,
  type AlgorithmId,
  type AlgorithmInfo,
  type InstructionSetId,
  type MemorySpec,
  type RngKind,
  type WorkerSpec,
} from "@/lib/bridge";

export function SettingsPage() {
  const { settings, config, setConfig, updateSettings, loadProfile, system } = useApp();
  const [algorithmList, setAlgorithmList] = useState<AlgorithmInfo[]>([]);
  const [seedText, setSeedText] = useState(`0x${config.seed.toString(16)}`);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    void fetchAlgorithms()
      .then(setAlgorithmList)
      .catch(() => undefined);
  }, []);

  useEffect(() => {
    setSeedText(`0x${config.seed.toString(16)}`);
  }, [config.seed]);

  const patch = (partial: Partial<typeof config>) => setConfig({ ...config, ...partial });

  const memoryMode = config.memory.mode;
  const setMemoryMode = (mode: string) => {
    let memory: MemorySpec = { mode: "auto" };
    if (mode === "megabytes") memory = { mode: "megabytes", megabytes: 1024 };
    if (mode === "percent") memory = { mode: "percent", percent: 50 };
    patch({ memory });
  };

  const workersMode = config.workers.mode;
  const setWorkersMode = (mode: string) => {
    const workers: WorkerSpec =
      mode === "manual" ? { mode: "manual", threads: 4 } : { mode: "auto" };
    patch({ workers });
  };

  const affinityMode = config.affinity.mode;
  const setAffinityMode = (mode: string) => {
    let affinity: Affinity = { mode: "all" };
    if (mode === "one_to_one") affinity = { mode: "one_to_one" };
    if (mode === "mask") affinity = { mode: "mask", mask: 0xff };
    patch({ affinity });
  };

  const toggleAlgorithm = (id: AlgorithmId, enabled: boolean) => {
    const current = config.sequence;
    const next = enabled
      ? Array.from(new Set([...current, id]))
      : current.filter((item) => item !== id);
    if (next.length === 0) {
      setError("At least one pattern must remain selected.");
      return;
    }
    setError(null);
    patch({ sequence: next });
  };

  const applySeed = (text: string) => {
    setSeedText(text);
    try {
      const cleaned = text.trim().replace(/_/g, "");
      const value = cleaned.toLowerCase().startsWith("0x")
        ? BigInt(cleaned)
        : BigInt(cleaned || "0");
      const masked = value & 0xffffffffffffffffn;
      patch({ seed: Number(masked) });
      setError(null);
    } catch {
      setError("The seed must be a decimal or 0x-prefixed hexadecimal number.");
    }
  };

  const saveCustom = async () => {
    try {
      await saveCustomProfile(config);
      updateSettings({ profile: "custom" });
      setStatus("Saved as the Custom profile.");
    } catch (reason) {
      setError(String(reason));
    }
  };

  const memoryAvailable = system?.memory_available_mib ?? 0;

  return (
    <div className="space-y-3 animate-fade-in">
      <header className="flex flex-wrap items-end gap-2">
        <div>
          <h1 className="text-[15px] font-medium tracking-tight">Settings</h1>
          <p className="text-2xs text-muted-foreground">
            Everything here is stored locally. The Testing page always starts a
            sensible test with these values.
          </p>
        </div>
        <div className="ml-auto flex items-center gap-2">
          <Select value={settings.profile} onValueChange={(value) => void loadProfile(value)}>
            <SelectTrigger className="w-[180px]">
              <SelectValue placeholder="Profile" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="quick">Quick</SelectItem>
              <SelectItem value="standard">Standard</SelectItem>
              <SelectItem value="extended">Extended</SelectItem>
              <SelectItem value="maximum_coverage">Maximum Coverage</SelectItem>
              <SelectItem value="custom">Custom</SelectItem>
            </SelectContent>
          </Select>
          <Button variant="secondary" onClick={() => void saveCustom()}>
            <Save />
            Save as Custom
          </Button>
        </div>
      </header>

      {error ? (
        <div className="rounded-md border border-danger/30 bg-danger/5 px-3 py-2 text-[12px] text-danger">
          {error}
        </div>
      ) : null}
      {status ? (
        <div className="rounded-md border border-ok/30 bg-ok/5 px-3 py-2 text-[12px] text-ok">
          {status}
        </div>
      ) : null}

      <div className="grid gap-3 lg:grid-cols-2">
        <section className="panel">
          <SectionTitle>Memory and threads</SectionTitle>
          <div className="space-y-3 p-4">
            <Field label="Memory">
              <Select value={memoryMode} onValueChange={setMemoryMode}>
                <SelectTrigger>
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="auto">Automatic (leaves Windows headroom)</SelectItem>
                  <SelectItem value="megabytes">Fixed size in MiB</SelectItem>
                  <SelectItem value="percent">Percentage of available</SelectItem>
                </SelectContent>
              </Select>
            </Field>

            {config.memory.mode === "megabytes" ? (
              <Field label="Size (MiB)">
                <Input
                  type="number"
                  min={16}
                  value={config.memory.megabytes}
                  onChange={(event) =>
                    patch({
                      memory: {
                        mode: "megabytes",
                        megabytes: Math.max(16, Number(event.target.value) || 16),
                      },
                    })
                  }
                />
              </Field>
            ) : null}

            {config.memory.mode === "percent" ? (
              <Field label={`Percentage of available${memoryAvailable ? ` (${memoryAvailable} MiB free)` : ""}`}>
                <Input
                  type="number"
                  min={1}
                  max={100}
                  value={config.memory.percent}
                  onChange={(event) =>
                    patch({
                      memory: {
                        mode: "percent",
                        percent: Math.min(100, Math.max(1, Number(event.target.value) || 1)),
                      },
                    })
                  }
                />
              </Field>
            ) : null}

            <Field label="Worker threads">
              <div className="flex gap-2">
                <Select value={workersMode} onValueChange={setWorkersMode}>
                  <SelectTrigger>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="auto">Automatic (one per logical CPU)</SelectItem>
                    <SelectItem value="manual">Manual</SelectItem>
                  </SelectContent>
                </Select>
                {config.workers.mode === "manual" ? (
                  <Input
                    type="number"
                    min={1}
                    max={64}
                    className="w-[84px]"
                    value={config.workers.threads}
                    onChange={(event) =>
                      patch({
                        workers: {
                          mode: "manual",
                          threads: Math.min(64, Math.max(1, Number(event.target.value) || 1)),
                        },
                      })
                    }
                  />
                ) : null}
              </div>
            </Field>

            <Field label="CPU affinity">
              <div className="flex gap-2">
                <Select value={affinityMode} onValueChange={setAffinityMode}>
                  <SelectTrigger>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="all">Any processor</SelectItem>
                    <SelectItem value="one_to_one">Worker i → processor i</SelectItem>
                    <SelectItem value="mask">Bitmask</SelectItem>
                  </SelectContent>
                </Select>
                {config.affinity.mode === "mask" ? (
                  <Input
                    className="w-[120px] font-mono"
                    value={`0x${config.affinity.mask.toString(16)}`}
                    onChange={(event) => {
                      try {
                        const text = event.target.value.trim().replace(/^0x/i, "");
                        const mask = BigInt(`0x${text || "0"}`) & 0xffffffffffffffffn;
                        patch({ affinity: { mode: "mask", mask: Number(mask) } });
                      } catch {
                        /* keep the previous mask while the text is incomplete */
                      }
                    }}
                  />
                ) : null}
              </div>
            </Field>
          </div>
        </section>

        <section className="panel">
          <SectionTitle>Access and instruction set</SectionTitle>
          <div className="space-y-3 p-4">
            <Field label="Instruction set (resolved at runtime; unsupported ones are refused)">
              <Select
                value={config.instruction_set}
                onValueChange={(value) => patch({ instruction_set: value as InstructionSetId })}
              >
                <SelectTrigger>
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="auto">Auto (widest supported)</SelectItem>
                  <SelectItem value="scalar">Scalar (portable)</SelectItem>
                  <SelectItem value="sse2">SSE2</SelectItem>
                  <SelectItem value="avx">AVX (integer kernel: SSE2)</SelectItem>
                  <SelectItem value="avx2">AVX2</SelectItem>
                  <SelectItem value="avx512">AVX-512 (when compiled and supported)</SelectItem>
                </SelectContent>
              </Select>
            </Field>

            <Toggle
              label="Cache-bypass access"
              hint="Non-temporal stores and flushed reads. Best effort — the CPU or a hypervisor may still keep lines."
              checked={config.cache_mode.mode === "bypass"}
              onChange={(checked) =>
                patch({ cache_mode: checked ? { mode: "bypass", require: false } : { mode: "normal" } })
              }
            />

            {config.cache_mode.mode === "bypass" ? (
              <Toggle
                label="Require cache bypass"
                hint="Refuse to start instead of falling back to cached access."
                checked={config.cache_mode.require}
                onChange={(checked) =>
                  patch({ cache_mode: { mode: "bypass", require: checked } })
                }
              />
            ) : null}

            <Toggle
              label="Stop on first error"
              hint="Off keeps counting mismatches until the run ends."
              checked={config.stop.stop_on_error}
              onChange={(checked) =>
                patch({ stop: { ...config.stop, stop_on_error: checked } })
              }
            />

            <Toggle
              label="Stop after a duration"
              checked={config.stop.max_duration_secs !== null}
              onChange={(checked) =>
                patch({
                  stop: {
                    ...config.stop,
                    max_duration_secs: checked ? 30 * 60 : null,
                  },
                })
              }
            />
            {config.stop.max_duration_secs !== null ? (
              <Field label="Duration limit (minutes)">
                <Input
                  type="number"
                  min={1}
                  value={Math.round((config.stop.max_duration_secs ?? 0) / 60)}
                  onChange={(event) =>
                    patch({
                      stop: {
                        ...config.stop,
                        max_duration_secs: Math.max(1, Number(event.target.value) || 1) * 60,
                      },
                    })
                  }
                />
              </Field>
            ) : null}

            <Toggle
              label="Stop at a coverage target"
              checked={config.stop.target_coverage !== null}
              onChange={(checked) =>
                patch({
                  stop: { ...config.stop, target_coverage: checked ? 100 : null },
                })
              }
            />
            {config.stop.target_coverage !== null ? (
              <Field label="Coverage target (%)">
                <Input
                  type="number"
                  min={1}
                  max={100}
                  value={config.stop.target_coverage ?? 100}
                  onChange={(event) =>
                    patch({
                      stop: {
                        ...config.stop,
                        target_coverage: Math.min(100, Math.max(1, Number(event.target.value) || 1)),
                      },
                    })
                  }
                />
              </Field>
            ) : null}
          </div>
        </section>

        <section className="panel">
          <SectionTitle>Patterns</SectionTitle>
          <div className="space-y-2.5 p-4">
            <div className="grid grid-cols-2 gap-x-4 gap-y-1.5">
              {algorithmList.map((algorithm) => (
                <Toggle
                  key={algorithm.id}
                  label={algorithm.label}
                  title={algorithm.description}
                  checked={config.sequence.includes(algorithm.id)}
                  onChange={(checked) => toggleAlgorithm(algorithm.id, checked)}
                />
              ))}
            </div>
            <div className="grid grid-cols-2 gap-3 pt-1">
              <Field label="Sequence iterations">
                <Input
                  type="number"
                  min={1}
                  max={1024}
                  value={config.iterations}
                  onChange={(event) =>
                    patch({ iterations: Math.min(1024, Math.max(1, Number(event.target.value) || 1)) })
                  }
                />
              </Field>
              <Field label="Retention hold (ms)">
                <Input
                  type="number"
                  min={0}
                  max={10000}
                  value={config.retention_hold_ms}
                  onChange={(event) =>
                    patch({
                      retention_hold_ms: Math.min(10000, Math.max(0, Number(event.target.value) || 0)),
                    })
                  }
                />
              </Field>
              <Field label="RNG">
                <Select
                  value={config.rng}
                  onValueChange={(value) => patch({ rng: value as RngKind })}
                >
                  <SelectTrigger>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="fast">Fast (ChaCha8 from the seed)</SelectItem>
                    <SelectItem value="seeded">Seeded (exactly reproducible)</SelectItem>
                    <SelectItem value="system">System entropy</SelectItem>
                  </SelectContent>
                </Select>
              </Field>
              <Field label="Seed">
                <Input
                  className="font-mono"
                  value={seedText}
                  onChange={(event) => applySeed(event.target.value)}
                />
              </Field>
            </div>
          </div>
        </section>

        <section className="panel">
          <SectionTitle>Behaviour</SectionTitle>
          <div className="space-y-3 p-4">
            <Toggle
              label="Start a test when the app opens"
              checked={settings.autostart}
              onChange={(checked) => updateSettings({ autostart: checked })}
            />
            <Toggle
              label="Beep on an error"
              checked={settings.beep_on_error}
              onChange={(checked) => updateSettings({ beep_on_error: checked })}
            />
            <Toggle
              label="Beep when a run finishes"
              checked={settings.beep_on_finish}
              onChange={(checked) => updateSettings({ beep_on_finish: checked })}
            />
            <Toggle
              label="Read HWiNFO sensors"
              hint="Shows temperature, clocks, power and DRAM temperatures when HWiNFO publishes them. Blank when it does not — nothing is invented."
              checked={settings.hwinfo}
              onChange={(checked) => updateSettings({ hwinfo: checked })}
            />
            <Toggle
              label="Reduce motion"
              checked={settings.reduce_motion}
              onChange={(checked) => updateSettings({ reduce_motion: checked })}
            />
          </div>
        </section>
      </div>
    </div>
  );
}

function SectionTitle({ children }: { children: ReactNode }) {
  return (
    <header className="border-b border-border/70 px-4 py-2.5">
      <span className="text-[11px] font-medium uppercase tracking-[0.14em] text-muted-foreground">
        {children}
      </span>
    </header>
  );
}

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="space-y-1.5">
      <Label className="block">{label}</Label>
      {children}
    </div>
  );
}

function Toggle({
  label,
  hint,
  title,
  checked,
  onChange,
}: {
  label: string;
  hint?: string;
  title?: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <div className="flex items-start justify-between gap-3" title={title}>
      <div className="min-w-0">
        <div className="text-[12.5px] text-foreground">{label}</div>
        {hint ? (
          <div className="mt-0.5 text-2xs leading-relaxed text-muted-foreground">{hint}</div>
        ) : null}
      </div>
      <Switch checked={checked} onCheckedChange={onChange} />
    </div>
  );
}
