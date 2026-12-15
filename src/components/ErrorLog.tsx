import { useState } from "react";
import { Copy, Check, Download } from "lucide-react";
import {
  Accordion,
  AccordionContent,
  AccordionItem,
  AccordionTrigger,
} from "@/components/ui/accordion";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import type { ErrorRecord } from "@/lib/bridge";
import {
  formatAddress,
  formatHex,
  formatPercent,
  formatTimestamp,
} from "@/lib/format";

export function ErrorLog({
  errors,
  total,
  truncated,
  onExport,
}: {
  errors: ErrorRecord[];
  total: number;
  truncated: boolean;
  onExport?: (format: "csv" | "json") => void;
}) {
  const [copied, setCopied] = useState(false);

  const copy = async () => {
    const text = errors
      .map(
        (error) =>
          `#${error.index} worker=${error.worker} algorithm=${error.algorithm} address=${formatAddress(error.address)} ` +
          `expected=${formatHex(error.expected)} actual=${formatHex(error.actual)} xor=${formatHex(error.xor)} ` +
          `coverage=${error.coverage_percent.toFixed(1)}% elapsed=${error.elapsed_ms}ms`,
      )
      .join("\n");
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      setCopied(false);
    }
  };

  return (
    <section className="panel">
      <header className="flex flex-wrap items-center gap-2 border-b border-border/70 px-4 py-2.5">
        <span className="text-[11px] font-medium uppercase tracking-[0.14em] text-muted-foreground">
          Error log
        </span>
        {total > 0 ? (
          <Badge variant="danger">
            {total} {total === 1 ? "mismatch" : "mismatches"}
          </Badge>
        ) : (
          <Badge variant="neutral">no mismatches</Badge>
        )}
        {truncated ? (
          <Badge variant="warn">records truncated — every mismatch is still counted</Badge>
        ) : null}
        <div className="ml-auto flex items-center gap-1.5">
          <Button
            variant="ghost"
            size="sm"
            onClick={copy}
            disabled={errors.length === 0}
          >
            {copied ? <Check /> : <Copy />}
            {copied ? "Copied" : "Copy"}
          </Button>
          {onExport ? (
            <>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => onExport("csv")}
                disabled={total === 0}
              >
                <Download />
                CSV
              </Button>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => onExport("json")}
                disabled={total === 0}
              >
                <Download />
                JSON
              </Button>
            </>
          ) : null}
        </div>
      </header>

      <div className="px-4 py-3">
        {errors.length === 0 ? (
          <p className="text-[12px] leading-relaxed text-muted-foreground">
            No word has read back different from what was written. That is the
            absence of a mismatch during this run, nothing more: a test that
            has not finished its iterations, or was stopped, has not cleared
            the memory.
          </p>
        ) : (
          <>
            <p className="mb-2 text-[12px] leading-relaxed text-muted-foreground">
              A mismatch means a word did not read back as written. It can come
              from the memory modules, the memory controller, the CPU cache, the
              bus, an unstable overclock or XMP/EXPO profile, a driver or a
              thermal problem — a test cannot tell which, and this report does
              not claim a faulty module.
            </p>
            <Accordion type="multiple" className="rounded-md border border-border/70">
              {errors.slice(0, 60).map((error) => (
                <AccordionItem key={`${error.index}-${error.address}`} value={String(error.index)}>
                  <AccordionTrigger className="px-3">
                    <span className="flex min-w-0 flex-1 items-center gap-2">
                      <span className="tabular text-muted-foreground">#{error.index}</span>
                      <span className="truncate font-mono text-[12px]">
                        {formatAddress(error.address)}
                      </span>
                      <span className="tabular text-2xs text-muted-foreground">
                        xor {formatHex(error.xor)}
                      </span>
                      <span className="ml-auto tabular text-2xs text-muted-foreground">
                        {formatPercent(error.coverage_percent)} covered
                      </span>
                    </span>
                  </AccordionTrigger>
                  <AccordionContent className="px-3">
                    <dl className="grid grid-cols-2 gap-x-6 gap-y-1 sm:grid-cols-3">
                      <Detail label="Expected" value={formatHex(error.expected)} mono />
                      <Detail label="Actual" value={formatHex(error.actual)} mono />
                      <Detail label="Differing bits" value={formatHex(error.xor)} mono />
                      <Detail label="Address" value={formatAddress(error.address)} mono />
                      <Detail label="Worker" value={String(error.worker)} />
                      <Detail label="Pattern" value={error.algorithm.replace(/_/g, " ")} />
                      <Detail label="Coverage at error" value={formatPercent(error.coverage_percent)} />
                      <Detail label="Elapsed" value={`${(error.elapsed_ms / 1000).toFixed(1)} s`} />
                      <Detail label="Time" value={formatTimestamp(error.timestamp_ms)} />
                      <Detail label="Page" value={String(error.page)} />
                      <Detail label="Word offset" value={String(error.offset_words)} />
                    </dl>
                    <p className="mt-2 text-2xs leading-relaxed text-muted-foreground/80">
                      One differing bit points at a single data line; several
                      bits at once point at a bus, a block or a timing issue.
                      Neither pattern names the component at fault.
                    </p>
                  </AccordionContent>
                </AccordionItem>
              ))}
            </Accordion>
            {errors.length > 60 ? (
              <p className="mt-2 text-2xs text-muted-foreground">
                Showing the first 60 of {errors.length} recorded mismatches.
                Export for the full list.
              </p>
            ) : null}
          </>
        )}
      </div>
    </section>
  );
}

function Detail({
  label,
  value,
  mono = false,
}: {
  label: string;
  value: string;
  mono?: boolean;
}) {
  return (
    <div className="min-w-0">
      <dt className="text-2xs uppercase tracking-[0.1em] text-muted-foreground/70">
        {label}
      </dt>
      <dd className={`truncate text-[12px] text-foreground ${mono ? "font-mono" : ""}`}>
        {value}
      </dd>
    </div>
  );
}
