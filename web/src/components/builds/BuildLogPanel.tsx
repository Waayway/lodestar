// The live log panel: follows the tail unless the reader scrolls up or pauses, with a
// substring filter, an errors-only toggle, line numbers, visually distinct phase markers, and
// copy/download of the whole log. Renders every line as plain text, never as HTML.
import { useLayoutEffect, useRef, useState } from "preact/hooks";
import { toast } from "sonner";
import { Copy, Download, Pause, Resume } from "@/icons";
import { Button } from "@/components/ui/button";
import { useBuildLog } from "@/connection/hooks";
import { cn } from "@/lib/cn";
import { filterLines, isMarkerLine, isTruncationLine } from "@/lib/buildLog";

/** At most this many of the newest matching lines are kept in the DOM; a 16 MiB log can hold
 * hundreds of thousands of lines, and a browser tab does not render that many rows happily. */
const MAX_RENDERED_LINES = 5000;

/** How close to the bottom (px) still counts as "at the end", so a near-exact scroll position
 * does not flicker the pinned state. */
const BOTTOM_SLOP_PX = 24;

export function BuildLogPanel({ commit }: { commit: string }) {
  const { log, error } = useBuildLog(commit);
  const [paused, setPaused] = useState(false);
  const [frozenText, setFrozenText] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const [errorsOnly, setErrorsOnly] = useState(false);
  const [pinned, setPinned] = useState(true);
  const scroller = useRef<HTMLDivElement>(null);

  const liveText = log?.text ?? "";
  const shownText = paused ? (frozenText ?? liveText) : liveText;

  useLayoutEffect(() => {
    const el = scroller.current;
    if (el && pinned && !paused) el.scrollTop = el.scrollHeight;
  }, [shownText, pinned, paused]);

  function togglePause() {
    if (paused) {
      setFrozenText(null);
      setPaused(false);
      setPinned(true);
    } else {
      setFrozenText(liveText);
      setPaused(true);
    }
  }

  function jumpToLatest() {
    setPinned(true);
    const el = scroller.current;
    if (el) el.scrollTop = el.scrollHeight;
  }

  const matched = shownText === "" ? [] : filterLines(shownText, { substring: filter, errorsOnly });
  const windowed = matched.length > MAX_RENDERED_LINES ? matched.slice(-MAX_RENDERED_LINES) : matched;
  const hiddenAbove = matched.length - windowed.length;
  const firstLineNumber = hiddenAbove + 1;

  // Browsers give the clipboard to HTTPS pages only; over plain HTTP there is Download.
  const canCopy = navigator.clipboard !== undefined;

  async function copyLog() {
    try {
      await navigator.clipboard.writeText(matched.join("\n"));
    } catch (e) {
      toast.error("Could not copy the log", { description: (e as Error).message });
    }
  }

  function downloadLog() {
    const blob = new Blob([log?.text ?? ""], { type: "text/plain" });
    const url = URL.createObjectURL(blob);
    try {
      const a = document.createElement("a");
      a.href = url;
      a.download = `${commit}.log`;
      a.click();
    } finally {
      URL.revokeObjectURL(url);
    }
  }

  return (
    <div data-build-log className="border-line bg-log-bg flex flex-col gap-0 overflow-hidden rounded-sm border">
      <div className="border-line bg-panel flex flex-wrap items-center gap-1.5 border-b px-2.5 py-1.5">
        <input
          type="text"
          value={filter}
          onInput={(e) => setFilter(e.currentTarget.value)}
          placeholder="Filter…"
          aria-label="Filter the log"
          className="border-line bg-panel text-fg placeholder:text-faint min-w-0 flex-1 rounded-sm border px-2 py-1 text-xs"
        />
        <Button
          type="button"
          variant="outline"
          size="sm"
          aria-pressed={errorsOnly}
          data-errors-only={errorsOnly}
          onClick={() => setErrorsOnly((v) => !v)}
        >
          Errors only
        </Button>
        <Button type="button" variant="outline" size="sm" data-paused={paused} onClick={togglePause}>
          {paused ? (
            <>
              <Resume aria-hidden="true" />
              Resume
            </>
          ) : (
            <>
              <Pause aria-hidden="true" />
              Pause
            </>
          )}
        </Button>
        {canCopy && (
          <Button type="button" variant="ghost" size="sm" onClick={() => void copyLog()}>
            <Copy aria-hidden="true" />
            Copy
          </Button>
        )}
        <Button type="button" variant="ghost" size="sm" onClick={downloadLog} disabled={log === null}>
          <Download aria-hidden="true" />
          Download
        </Button>
      </div>
      <div className="relative min-h-0">
        {!pinned && !paused && (
          <Button
            type="button"
            variant="outline"
            size="sm"
            data-jump-to-latest
            className="bg-panel hover:bg-chip absolute right-3 bottom-3 z-10 shadow-lg"
            onClick={jumpToLatest}
          >
            Jump to latest
          </Button>
        )}
        <div
          ref={scroller}
          onScroll={(e) => {
            const el = e.currentTarget;
            setPinned(el.scrollHeight - el.scrollTop - el.clientHeight < BOTTOM_SLOP_PX);
          }}
          className="text-log-fg max-h-96 overflow-auto px-0 py-2 font-mono text-xs leading-relaxed"
        >
          {error && log === null ? (
            <p className="text-log-cmd m-0 px-3">Could not load the log: {error}</p>
          ) : log === null ? (
            <p className="m-0 px-3 opacity-75">Loading log</p>
          ) : windowed.length === 0 ? (
            <p className="m-0 px-3 opacity-75">{matched.length === 0 && liveText !== "" ? "No lines match the filter." : "The log is empty so far."}</p>
          ) : (
            <>
              {hiddenAbove > 0 && (
                <p data-log-hidden-above className="text-log-ink-dim m-0 px-3 pb-1 italic">
                  {hiddenAbove} earlier {hiddenAbove === 1 ? "line" : "lines"} not shown.
                </p>
              )}
              {windowed.map((line, i) => (
                <div
                  key={i}
                  data-log-line
                  data-log-line-kind={isMarkerLine(line) ? "marker" : isTruncationLine(line) ? "truncation" : "output"}
                  className={cn(
                    "flex gap-3 px-3 break-all whitespace-pre-wrap",
                    isMarkerLine(line) && "text-log-phase font-semibold",
                    isTruncationLine(line) && "text-log-ink-dim italic",
                  )}
                >
                  <span aria-hidden="true" className="text-log-ink-dim w-10 shrink-0 text-right select-none tabular-nums">
                    {firstLineNumber + i}
                  </span>
                  <span className="min-w-0 flex-1">{line}</span>
                </div>
              ))}
            </>
          )}
        </div>
      </div>
    </div>
  );
}
