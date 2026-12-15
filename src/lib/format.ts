export function formatMiB(mib: number): string {
  if (mib >= 1024) {
    return `${(mib / 1024).toFixed(mib >= 10 * 1024 ? 0 : 1)} GiB`;
  }
  return `${Math.round(mib)} MiB`;
}

export function formatBytes(bytes: number): string {
  return formatMiB(bytes / (1024 * 1024));
}

export function formatThroughput(mbps: number): string {
  if (!Number.isFinite(mbps) || mbps <= 0) {
    return "—";
  }
  return `${mbps.toFixed(mbps >= 100 ? 0 : 1)} MiB/s`;
}

export function formatDuration(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) {
    return "0s";
  }
  const total = Math.floor(ms / 1000);
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = total % 60;
  if (hours > 0) {
    return `${hours}h ${minutes.toString().padStart(2, "0")}m`;
  }
  if (minutes > 0) {
    return `${minutes}m ${seconds.toString().padStart(2, "0")}s`;
  }
  return `${seconds}s`;
}

export function formatPercent(value: number): string {
  if (!Number.isFinite(value)) {
    return "—";
  }
  return `${value.toFixed(value >= 99.95 || value === 0 ? 0 : 1)}%`;
}

export function formatHex(value: number, digits = 16): string {
  if (!Number.isFinite(value)) {
    return "—";
  }
  const safe = BigInt(Math.max(0, Math.trunc(value)));
  return `0x${safe.toString(16).padStart(digits, "0").toUpperCase()}`;
}

export function formatAddress(value: number): string {
  return formatHex(value, 12);
}

export function formatTimestamp(ms: number): string {
  if (!ms) {
    return "—";
  }
  const date = new Date(ms);
  return date.toLocaleString(undefined, {
    year: "numeric",
    month: "short",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function formatClock(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = total % 60;
  const parts = [minutes, seconds].map((part) => part.toString().padStart(2, "0"));
  return hours > 0 ? `${hours}:${parts.join(":")}` : parts.join(":");
}

/** The unit HWiNFO reports for a reading, kept as-is. */
export function formatSensor(value: number | null, unit: string): string {
  if (value === null || !Number.isFinite(value)) {
    return "—";
  }
  return `${value.toFixed(unit === "MHz" ? 0 : 1)} ${unit}`;
}
