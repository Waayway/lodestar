// Build logs as the dashboard holds them. Same byte-offset merge as `applyLog.ts` (`offset`,
// `next` count bytes of the log), plus the pure helpers the live log panel needs: telling a
// marker line from ordinary output, spotting the size cap's truncation marker, and filtering.
import type { BuildLogChunk } from "@/bindings/BuildLogChunk";

export type HeldBuildLog = { text: string; bytes: number };

export type Merge = { kind: "appended"; log: HeldBuildLog } | { kind: "duplicate" } | { kind: "gap" };

const encoder = new TextEncoder();
const decoder = new TextDecoder();

export function byteLength(s: string): number {
  return encoder.encode(s).length;
}

export function fromText(text: string): HeldBuildLog {
  return { text, bytes: byteLength(text) };
}

/**
 * Merges one `BuildLogChunk` into the held log, by bytes: a chunk that starts past the held
 * end means something was missed (a gap: refetch from the last offset); one that ends at or
 * before the held end is a resend (duplicate, e.g. a WebSocket reconnect replaying a chunk
 * already caught up through the REST offset call).
 */
export function mergeBuildLogChunk(held: HeldBuildLog | undefined, chunk: BuildLogChunk): Merge {
  const bytes = held?.bytes ?? 0;
  if (chunk.offset > bytes) return { kind: "gap" };
  if (chunk.next <= bytes) return { kind: "duplicate" };
  const skip = bytes - chunk.offset;
  const tail = skip === 0 ? chunk.data : decoder.decode(encoder.encode(chunk.data).subarray(skip));
  return {
    kind: "appended",
    log: { text: (held?.text ?? "") + tail, bytes: chunk.next },
  };
}

/** Lodestar's own phase/run marker lines (`build_log::marker_line` on the server): `── text`. */
export function isMarkerLine(line: string): boolean {
  return line.startsWith("── ");
}

/** The size cap's "… N bytes omitted …" marker, written once a commit's log goes over the cap. */
const TRUNCATION_LINE = /^… \d+ bytes omitted …$/;

export function isTruncationLine(line: string): boolean {
  return TRUNCATION_LINE.test(line);
}

/** True for a C0 control character other than `\n`/`\t`, or an ANSI escape (`\x1b`): the server
 * strips these before writing, so a held log should never contain one; used by tests only. */
export function containsAnsiOrControl(text: string): boolean {
  // eslint-disable-next-line no-control-regex -- checking exactly for the bytes the server strips
  return /[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]/.test(text);
}

export type LogFilter = { substring: string; errorsOnly: boolean };

/** The lines of `text` (split on `\n`) that pass `filter`; marker lines always pass (the brief:
 * they stay visually distinct regardless of the filter, so phase changes are never hidden). */
export function filterLines(text: string, filter: LogFilter): string[] {
  return text.split("\n").filter((line) => {
    if (isMarkerLine(line)) return true;
    if (filter.errorsOnly && !line.includes("error")) return false;
    if (filter.substring && !line.includes(filter.substring)) return false;
    return true;
  });
}
