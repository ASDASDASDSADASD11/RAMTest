import { useEffect, useMemo, useRef, useState, type MouseEvent } from "react";
import type { CoverageSnapshot, ErrorRecord } from "@/lib/bridge";
import { formatAddress, formatHex, formatPercent } from "@/lib/format";

/**
 * The coverage heatmap: every 4 KiB page of the allocation as one cell.
 *
 * The engine returns a compact grid (`CoverageSnapshot`): one character per
 * cell — `0` not verified, `1` partially verified, `2` fully verified, `3` a
 * mismatch was recorded in the cell. For allocations larger than the cell
 * budget, a cell groups consecutive pages and the tooltip says how many.
 *
 * The grid is drawn on a canvas: tens of thousands of cells stay smooth, and
 * a second canvas draws the hover outline without repainting the grid.
 */

const STATE_LABEL = [
  "Not verified yet",
  "Partially verified",
  "Verified",
  "Mismatch recorded",
];

interface Hover {
  index: number;
  x: number;
  y: number;
}

interface HoverDetail {
  index: number;
  start: number;
  end: number;
  count: number;
  state: number;
  worker: number | null;
  errors: ErrorRecord[];
}

function cssColor(variable: string, fallback: string, alpha?: number): string {
  if (typeof window === "undefined") {
    return fallback;
  }
  const raw = getComputedStyle(document.documentElement)
    .getPropertyValue(variable)
    .trim();
  if (!raw) {
    return fallback;
  }
  return alpha === undefined ? `hsl(${raw})` : `hsl(${raw} / ${alpha})`;
}

function formatCellSize(pages: number): string {
  const kib = pages * 4;
  if (kib >= 1024) {
    return `${(kib / 1024).toFixed(kib >= 10 * 1024 ? 0 : 1)} MiB`;
  }
  return `${kib} KiB`;
}

export function CoverageHeatmap({
  snapshot,
  errors,
}: {
  snapshot: CoverageSnapshot | null;
  errors: ErrorRecord[];
}) {
  const wrapRef = useRef<HTMLDivElement>(null);
  const baseRef = useRef<HTMLCanvasElement>(null);
  const overlayRef = useRef<HTMLCanvasElement>(null);
  const [width, setWidth] = useState(0);
  const [hover, setHover] = useState<Hover | null>(null);

  useEffect(() => {
    const wrap = wrapRef.current;
    if (!wrap) {
      return;
    }
    const update = () => setWidth(wrap.clientWidth);
    update();
    const observer = new ResizeObserver(update);
    observer.observe(wrap);
    return () => observer.disconnect();
  }, [snapshot]);

  const columns = snapshot?.columns ?? 0;
  const rows = snapshot?.rows ?? 0;
  const cellSize = snapshot && columns > 0 && width > 0 ? width / columns : 0;
  const gridHeight = cellSize * rows;

  // The grid itself.
  useEffect(() => {
    const canvas = baseRef.current;
    if (!canvas || !snapshot || width <= 0 || snapshot.columns <= 0) {
      return;
    }
    const cols = snapshot.columns;
    const gridRows = snapshot.rows;
    const cell = width / cols;
    const height = cell * gridRows;
    const dpr = window.devicePixelRatio || 1;

    canvas.width = Math.max(1, Math.round(width * dpr));
    canvas.height = Math.max(1, Math.round(height * dpr));
    canvas.style.width = `${width}px`;
    canvas.style.height = `${height}px`;

    const ctx = canvas.getContext("2d");
    if (!ctx) {
      return;
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, height);

    const colors = {
      empty: cssColor("--muted", "#1c1c1f"),
      partial: cssColor("--accent", "#e7b85c", 0.42),
      full: cssColor("--accent", "#e7b85c"),
      error: cssColor("--danger", "#dc584e"),
    };
    const gap = cell >= 5 ? 1 : 0;
    const cells = snapshot.cells;
    const total = Math.min(cells.length, cols * gridRows);

    for (let index = 0; index < total; index++) {
      const code = cells.charCodeAt(index);
      ctx.fillStyle =
        code === 51
          ? colors.error
          : code === 50
            ? colors.full
            : code === 49
              ? colors.partial
              : colors.empty;
      const col = index % cols;
      const row = (index - col) / cols;
      ctx.fillRect(
        col * cell + gap,
        row * cell + gap,
        Math.max(0.5, cell - gap * 2),
        Math.max(0.5, cell - gap * 2),
      );
    }
  }, [snapshot, width]);

  // The hover outline, drawn separately so moving the mouse never repaints
  // the grid.
  useEffect(() => {
    const canvas = overlayRef.current;
    if (!canvas || !snapshot || width <= 0 || snapshot.columns <= 0) {
      return;
    }
    const cols = snapshot.columns;
    const gridRows = snapshot.rows;
    const cell = width / cols;
    const height = cell * gridRows;
    const dpr = window.devicePixelRatio || 1;

    canvas.width = Math.max(1, Math.round(width * dpr));
    canvas.height = Math.max(1, Math.round(height * dpr));
    canvas.style.width = `${width}px`;
    canvas.style.height = `${height}px`;

    const ctx = canvas.getContext("2d");
    if (!ctx) {
      return;
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, height);
    if (!hover) {
      return;
    }
    const col = hover.index % cols;
    const row = Math.floor(hover.index / cols);
    const size = Math.max(cell, 7);
    const x = col * cell + cell / 2 - size / 2;
    const y = row * cell + cell / 2 - size / 2;
    ctx.strokeStyle = "rgba(255, 255, 255, 0.9)";
    ctx.lineWidth = 1;
    ctx.strokeRect(
      Math.round(x) + 0.5,
      Math.round(y) + 0.5,
      Math.max(1, Math.round(size)),
      Math.max(1, Math.round(size)),
    );
  }, [hover, snapshot, width]);

  const detail = useMemo<HoverDetail | null>(() => {
    if (!snapshot || !hover) {
      return null;
    }
    const stride = Math.max(1, snapshot.stride_pages);
    const start = hover.index * stride;
    const end = Math.min(snapshot.total_pages, start + stride);
    const count = Math.max(0, end - start);
    const state = Math.max(
      0,
      Math.min(3, (snapshot.cells.charCodeAt(hover.index) || 48) - 48),
    );
    const matched: ErrorRecord[] = [];
    let worker: number | null = null;

    for (const entry of snapshot.workers) {
      const workerStart = entry.first_page;
      const workerEnd = workerStart + entry.pages;
      const overlapStart = Math.max(start, workerStart);
      const overlapEnd = Math.min(end, workerEnd);
      if (overlapEnd <= overlapStart) {
        continue;
      }
      if (worker === null) {
        worker = entry.worker;
      }
      const localStart = overlapStart - workerStart;
      const localEnd = overlapEnd - workerStart;
      for (const error of errors) {
        if (
          error.worker === entry.worker &&
          error.page >= localStart &&
          error.page < localEnd
        ) {
          matched.push(error);
        }
      }
    }

    return { index: hover.index, start, end, count, state, worker, errors: matched };
  }, [snapshot, hover, errors]);

  const onMove = (event: MouseEvent<HTMLDivElement>) => {
    if (!snapshot || snapshot.columns <= 0 || snapshot.rows <= 0) {
      return;
    }
    const rect = event.currentTarget.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) {
      return;
    }
    const cellW = rect.width / snapshot.columns;
    const cellH = rect.height / snapshot.rows;
    const col = Math.floor((event.clientX - rect.left) / cellW);
    const row = Math.floor((event.clientY - rect.top) / cellH);
    if (col < 0 || col >= snapshot.columns || row < 0 || row >= snapshot.rows) {
      setHover(null);
      return;
    }
    const index = row * snapshot.columns + col;
    if (index >= snapshot.cells.length) {
      setHover(null);
      return;
    }
    setHover({
      index,
      x: event.clientX - rect.left,
      y: event.clientY - rect.top,
    });
  };

  const stateColor =
    detail?.state === 3
      ? "hsl(var(--danger))"
      : detail?.state === 2
        ? "hsl(var(--accent))"
        : detail?.state === 1
          ? "hsl(var(--accent) / 0.7)"
          : "hsl(var(--muted-foreground))";

  const tooltipLeft =
    hover && width > 0 ? Math.max(0, Math.min(width - 260, hover.x + 12)) : 0;
  const tooltipTop =
    hover && gridHeight > 0
      ? hover.y > gridHeight - 150
        ? Math.max(0, hover.y - 148)
        : hover.y + 12
      : 0;

  return (
    <section className="panel">
      <header className="flex flex-wrap items-center gap-2 border-b border-border/70 px-4 py-2.5">
        <span className="text-[11px] font-medium uppercase tracking-[0.14em] text-muted-foreground">
          Coverage map
        </span>
        {snapshot ? (
          <span className="tabular text-2xs text-muted-foreground">
            {snapshot.verified_pages.toLocaleString()} of{" "}
            {snapshot.total_pages.toLocaleString()} pages verified ·{" "}
            {formatPercent(
              snapshot.total_pages > 0
                ? (snapshot.verified_pages / snapshot.total_pages) * 100
                : 0,
            )}
            {snapshot.error_pages > 0 ? (
              <span className="text-danger">
                {" "}
                · {snapshot.error_pages} error page
                {snapshot.error_pages === 1 ? "" : "s"}
              </span>
            ) : null}
          </span>
        ) : null}
        <span className="ml-auto text-2xs text-muted-foreground/70">
          {snapshot && snapshot.stride_pages > 1
            ? `each cell groups ${snapshot.stride_pages} pages (${formatCellSize(snapshot.stride_pages)})`
            : "one cell per 4 KiB page"}
        </span>
      </header>

      <div className="px-4 py-3">
        {snapshot ? (
          <>
            <div
              ref={wrapRef}
              className="relative select-none"
              onMouseMove={onMove}
              onMouseLeave={() => setHover(null)}
            >
              <canvas ref={baseRef} className="block w-full rounded-sm" />
              <canvas
                ref={overlayRef}
                className="pointer-events-none absolute left-0 top-0"
              />
              {hover && detail ? (
                <div
                  className="pointer-events-none absolute z-10 w-[248px] rounded-md border border-border bg-elevated/95 p-2.5 text-[11.5px] shadow-xl shadow-black/50"
                  style={{ left: tooltipLeft, top: tooltipTop }}
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-mono text-[11px] text-foreground">
                      {detail.count <= 1
                        ? `Page ${detail.start.toLocaleString()}`
                        : `Pages ${detail.start.toLocaleString()}–${(detail.end - 1).toLocaleString()}`}
                    </span>
                    <span
                      className="flex items-center gap-1.5 text-2xs"
                      style={{ color: stateColor }}
                    >
                      <span
                        className="size-1.5 rounded-full"
                        style={{ background: stateColor }}
                      />
                      {STATE_LABEL[detail.state] ?? "Unknown"}
                    </span>
                  </div>

                  <div className="mt-1 text-2xs text-muted-foreground">
                    {detail.count === 0
                      ? "Outside the allocation"
                      : detail.count === 1
                        ? "One 4 KiB page"
                        : `${detail.count} pages · ${formatCellSize(detail.count)}`}
                    {detail.worker !== null ? ` · worker ${detail.worker}` : ""}
                  </div>

                  {detail.errors.length > 0 ? (
                    <div className="mt-2 space-y-1 border-t border-border/70 pt-1.5">
                      {detail.errors.slice(0, 3).map((error) => (
                        <div
                          key={`${error.index}-${error.address}`}
                          className="text-2xs leading-relaxed"
                        >
                          <span className="text-danger">#{error.index}</span>{" "}
                          <span className="font-mono text-foreground">
                            {formatAddress(error.address)}
                          </span>
                          <div className="text-muted-foreground">
                            expected {formatHex(error.expected)} · got{" "}
                            {formatHex(error.actual)}
                          </div>
                        </div>
                      ))}
                      {detail.errors.length > 3 ? (
                        <div className="text-2xs text-muted-foreground">
                          +{detail.errors.length - 3} more in this cell
                        </div>
                      ) : null}
                    </div>
                  ) : detail.state === 3 ? (
                    <div className="mt-2 border-t border-border/70 pt-1.5 text-2xs text-muted-foreground">
                      A mismatch was recorded in this cell; its detail record is
                      beyond the stored list.
                    </div>
                  ) : null}
                </div>
              ) : null}
            </div>

            <div className="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1 text-2xs text-muted-foreground">
              <span className="flex items-center gap-1.5">
                <span className="size-2 rounded-[2px] bg-muted" />
                Not verified
              </span>
              <span className="flex items-center gap-1.5">
                <span className="size-2 rounded-[2px] bg-accent/40" />
                Partial
              </span>
              <span className="flex items-center gap-1.5">
                <span className="size-2 rounded-[2px] bg-accent" />
                Verified
              </span>
              <span className="flex items-center gap-1.5">
                <span className="size-2 rounded-[2px] bg-danger" />
                Mismatch
              </span>
              <span className="ml-auto text-muted-foreground/70">
                Hover a cell for its pages and any mismatch record.
              </span>
            </div>
          </>
        ) : (
          <p className="py-4 text-center text-[12px] text-muted-foreground">
            The page map appears as soon as a test starts: each cell fills in
            when the engine has read that page back and compared it.
          </p>
        )}
      </div>
    </section>
  );
}
