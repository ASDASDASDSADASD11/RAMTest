import { AppProvider, useApp } from "@/lib/app";
import { Sidebar } from "@/components/Sidebar";
import { TestingPage } from "@/pages/Testing";
import { BenchmarkPage } from "@/pages/Benchmark";
import { HistoryPage } from "@/pages/History";
import { SettingsPage } from "@/pages/SettingsPage";
import { AboutPage } from "@/pages/About";

function Shell() {
  const { page, settings } = useApp();

  return (
    <div className={`flex h-screen overflow-hidden ${settings.reduce_motion ? "motion-reduce" : ""}`}>
      <Sidebar />
      <main className="min-w-0 flex-1 overflow-y-auto">
        <div className="mx-auto w-full max-w-[1200px] px-5 py-4">
          {page === "testing" ? <TestingPage /> : null}
          {page === "benchmark" ? <BenchmarkPage /> : null}
          {page === "history" ? <HistoryPage /> : null}
          {page === "settings" ? <SettingsPage /> : null}
          {page === "about" ? <AboutPage /> : null}
        </div>
      </main>
    </div>
  );
}

export default function App() {
  return (
    <AppProvider>
      <Shell />
    </AppProvider>
  );
}
