import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import * as bridge from "./bridge";
import {
  type CoverageSnapshot,
  type CpuCapabilities,
  type EngineConfig,
  type ErrorRecord,
  type Plan,
  type Progress,
  type RunReport,
  type Sensors,
  type Settings,
  type SystemInfo,
  defaultSettings,
} from "./bridge";

export type Page = "testing" | "benchmark" | "history" | "settings" | "about";

export interface AppValue {
  page: Page;
  setPage: (page: Page) => void;
  settings: Settings;
  config: EngineConfig;
  setConfig: (config: EngineConfig) => void;
  updateSettings: (patch: Partial<Settings>) => void;
  loadProfile: (profile: string) => Promise<void>;
  system: SystemInfo | null;
  refreshSystem: () => Promise<void>;
  progress: Progress | null;
  plan: Plan | null;
  cpu: CpuCapabilities | null;
  report: RunReport | null;
  errors: ErrorRecord[];
  /** Per-page coverage heatmap of the running or last run. */
  coverage: CoverageSnapshot | null;
  running: boolean;
  paused: boolean;
  starting: boolean;
  notice: string | null;
  clearNotice: () => void;
  sensors: Sensors | null;
  start: () => Promise<void>;
  pause: () => Promise<void>;
  resume: () => Promise<void>;
  stop: () => Promise<void>;
  preview: boolean;
}

const AppContext = createContext<AppValue | null>(null);

const emptySettings = defaultSettings();

export function AppProvider({ children }: { children: ReactNode }) {
  const [page, setPage] = useState<Page>("testing");
  const [settings, setSettings] = useState<Settings>(emptySettings);
  const [config, setConfigState] = useState<EngineConfig>(emptySettings.config);
  const [system, setSystem] = useState<SystemInfo | null>(null);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [plan, setPlan] = useState<Plan | null>(null);
  const [cpu, setCpu] = useState<CpuCapabilities | null>(null);
  const [report, setReport] = useState<RunReport | null>(null);
  const [errors, setErrors] = useState<ErrorRecord[]>([]);
  const [coverage, setCoverage] = useState<CoverageSnapshot | null>(null);
  const [running, setRunning] = useState(false);
  const [starting, setStarting] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [sensors, setSensors] = useState<Sensors | null>(null);

  const autostarted = useRef(false);
  const persist = useRef<number | undefined>(undefined);

  const refreshSystem = useCallback(async () => {
    try {
      const info = await bridge.systemInfo();
      setSystem(info);
      setCpu(info.cpu);
    } catch (error) {
      setNotice(String(error));
    }
  }, []);

  useEffect(() => {
    void (async () => {
      try {
        const loaded = await bridge.settingsGet();
        setSettings(loaded);
        setConfigState(loaded.config);
      } catch {
        /* defaults are already in place */
      }
      await refreshSystem();
    })();
  }, [refreshSystem]);

  // Engine events: the whole interface follows these.
  useEffect(() => {
    let dispose: (() => void) | undefined;
    let alive = true;

    bridge
      .onEngineEvent((notice) => {
        if (notice.kind === "started") {
          if (notice.plan) setPlan(notice.plan);
          if (notice.cpu) setCpu(notice.cpu);
          setRunning(true);
          setStarting(false);
        } else if (notice.kind === "progress" && notice.progress) {
          setProgress(notice.progress);
          setRunning(
            notice.progress.state !== "finished" && notice.progress.state !== "stopping",
          );
        } else if (notice.kind === "error" && notice.error) {
          const record = notice.error;
          setErrors((list) => [record, ...list].slice(0, 500));
        } else if (notice.kind === "finished" && notice.report) {
          setReport(notice.report);
          setRunning(false);
          setProgress((previous) =>
            previous ? { ...previous, state: "finished" } : previous,
          );
          // Release the workers' buffers and take the joined report.
          void bridge
            .finishTest()
            .then((joined) => {
              if (joined) setReport(joined);
            })
            .catch(() => undefined);
          void refreshSystem();
        }
      })
      .then((fn) => {
        if (alive) dispose = fn;
        else fn();
      });

    return () => {
      alive = false;
      dispose?.();
    };
  }, [refreshSystem]);

  // A light fallback poll: if an event is ever missed, the tiles still move.
  useEffect(() => {
    const timer = window.setInterval(() => {
      void bridge.testStatus().then((status) => {
        if (status.active && status.progress && !status.finished) {
          setProgress((previous) =>
            previous && previous.elapsed_ms > status.progress!.elapsed_ms
              ? previous
              : status.progress,
          );
          setRunning(status.progress.state === "running" || status.progress.state === "paused");
        }
      });
    }, 2000);
    return () => window.clearInterval(timer);
  }, []);

  // Coverage heatmap: pulled from the engine's page bitmaps while the
  // Testing page is open. The snapshot is small (a fixed cell budget), so a
  // steady pull costs little and never blocks the workers.
  useEffect(() => {
    if (page !== "testing") {
      return;
    }
    let alive = true;
    const pull = () => {
      void bridge
        .coverageSnapshot(bridge.HEATMAP_COLUMNS, bridge.HEATMAP_MAX_CELLS)
        .then((snapshot) => {
          if (alive) setCoverage(snapshot);
        })
        .catch(() => undefined);
    };
    pull();
    const timer = window.setInterval(pull, 700);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, [page, running]);

  // HWiNFO: read only when the user turned the integration on.
  useEffect(() => {
    if (!settings.hwinfo) {
      setSensors(null);
      return;
    }
    let alive = true;
    const read = () => {
      void bridge
        .sensors()
        .then((value) => {
          if (alive) setSensors(value);
        })
        .catch(() => undefined);
    };
    read();
    const timer = window.setInterval(read, 2000);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, [settings.hwinfo]);

  const updateSettings = useCallback((patch: Partial<Settings>) => {
    setSettings((current) => {
      const next = { ...current, ...patch };
      window.clearTimeout(persist.current);
      persist.current = window.setTimeout(() => {
        void bridge.settingsSet(next).catch(() => undefined);
      }, 300);
      return next;
    });
  }, []);

  const setConfig = useCallback((next: EngineConfig) => {
    setConfigState(next);
    setSettings((current) => {
      const merged = { ...current, config: next };
      window.clearTimeout(persist.current);
      persist.current = window.setTimeout(() => {
        void bridge.settingsSet(merged).catch(() => undefined);
      }, 300);
      return merged;
    });
  }, []);

  const loadProfile = useCallback(
    async (profile: string) => {
      try {
        const loaded = await bridge.profileConfig(profile);
        setConfig(loaded);
        updateSettings({ profile });
      } catch (error) {
        setNotice(String(error));
      }
    },
    [setConfig, updateSettings],
  );

  const start = useCallback(async () => {
    setStarting(true);
    setNotice(null);
    setErrors([]);
    setReport(null);
    setCoverage(null);
    try {
      const result = await bridge.startTest(config);
      setPlan(result.plan);
      setCpu(result.cpu);
      setRunning(true);
      setPage("testing");
    } catch (error) {
      setStarting(false);
      setRunning(false);
      setNotice(String(error));
    }
  }, [config]);

  const pause = useCallback(async () => {
    try {
      await bridge.pauseTest();
    } catch (error) {
      setNotice(String(error));
    }
  }, []);

  const resume = useCallback(async () => {
    try {
      await bridge.resumeTest();
    } catch (error) {
      setNotice(String(error));
    }
  }, []);

  const stop = useCallback(async () => {
    try {
      await bridge.stopTest();
    } catch (error) {
      setNotice(String(error));
    }
  }, []);

  // Autostart: one test when the interface opens, if the setting is on.
  useEffect(() => {
    if (autostarted.current || !settings.autostart || !system) {
      return;
    }
    autostarted.current = true;
    void start();
  }, [settings.autostart, system, start]);

  const paused = progress?.state === "paused";

  const value = useMemo<AppValue>(
    () => ({
      page,
      setPage,
      settings,
      config,
      setConfig,
      updateSettings,
      loadProfile,
      system,
      refreshSystem,
      progress,
      plan,
      cpu,
      report,
      errors,
      coverage,
      running,
      paused,
      starting,
      notice,
      clearNotice: () => setNotice(null),
      sensors,
      start,
      pause,
      resume,
      stop,
      preview: !bridge.inTauri,
    }),
    [
      page,
      settings,
      config,
      setConfig,
      updateSettings,
      loadProfile,
      system,
      refreshSystem,
      progress,
      plan,
      cpu,
      report,
      errors,
      coverage,
      running,
      paused,
      starting,
      notice,
      sensors,
      start,
      pause,
      resume,
      stop,
    ],
  );

  return <AppContext.Provider value={value}>{children}</AppContext.Provider>;
}

export function useApp(): AppValue {
  const value = useContext(AppContext);
  if (!value) {
    throw new Error("useApp must be used inside AppProvider");
  }
  return value;
}
