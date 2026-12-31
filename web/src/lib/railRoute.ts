// The fleet page's own route: which (repo, channel) rail is shown, and what is selected in the
// inspector (nothing, a commit, or a machine) — kept in the URL hash so it is linkable and
// back-able, the same pattern `lib/route`'s page routing already uses. `lib/route`'s own
// `parseRoute` only matches "#/builds" and "#/services" exactly, so any of this module's richer
// hashes ("#/servers/stable/commit/abc123") still fall through to the fleet page.
import { useEffect, useState } from "preact/hooks";

export type Selection = { kind: "none" } | { kind: "commit"; commit: string } | { kind: "machine"; name: string };

export type FleetRoute = {
  repo: string | null;
  channel: string | null;
  selection: Selection;
};

const NONE: Selection = { kind: "none" };

/** A hash part percent-decoded; a mistyped one ("%") is kept as it is rather than throwing. */
function decode(part: string): string {
  try {
    return decodeURIComponent(part);
  } catch {
    return part;
  }
}

export function parseFleetRoute(hash: string): FleetRoute {
  const parts = hash
    .replace(/^#\/?/, "")
    .split("/")
    .filter(Boolean)
    .map(decode);
  const [repo = null, channel = null, kind, id] = parts;
  if (kind === "commit" && id) return { repo, channel, selection: { kind: "commit", commit: id } };
  if (kind === "machine" && id) return { repo, channel, selection: { kind: "machine", name: id } };
  return { repo, channel, selection: NONE };
}

/** The hash for a (repo, channel) and what should be selected there. */
export function fleetHash(repo: string, channel: string, selection: Selection = NONE): string {
  const base = `#/${encodeURIComponent(repo)}/${encodeURIComponent(channel)}`;
  if (selection.kind === "commit") return `${base}/commit/${encodeURIComponent(selection.commit)}`;
  if (selection.kind === "machine") return `${base}/machine/${encodeURIComponent(selection.name)}`;
  return base;
}

export function goToFleet(repo: string, channel: string, selection: Selection = NONE): void {
  location.hash = fleetHash(repo, channel, selection);
}

/** The fleet route; follows the browser's back/forward and link clicks, like `useRoute`. */
export function useFleetRoute(): FleetRoute {
  const [route, setRoute] = useState<FleetRoute>(() => parseFleetRoute(window.location.hash));
  useEffect(() => {
    const onChange = () => setRoute(parseFleetRoute(window.location.hash));
    window.addEventListener("hashchange", onChange);
    return () => window.removeEventListener("hashchange", onChange);
  }, []);
  return route;
}
