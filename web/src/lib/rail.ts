// Pure helpers that build the rail's view of a channel from the existing feeds: `BuildsView`
// (`/api/builds/recent`, the repo's recent build history) and `Snapshot` (`/api/snapshot`, who
// runs what). No new data and no new endpoint: this only reshapes what the dashboard already
// fetches (see `connection/hooks.useRecentBuilds`, already wired before this file existed).
import type { BuildView } from "@/bindings/BuildView";
import type { ChannelView } from "@/bindings/ChannelView";
import type { HostView } from "@/bindings/HostView";
import type { RepoView } from "@/bindings/RepoView";
import type { Snapshot } from "@/bindings/Snapshot";
import { stripDirty } from "@/lib/format";

export type RepoChannel = { repo: string; channel: string };

/** Every repo name the snapshot knows, `repos` when the server sends it, else the distinct
 * `host.repo`/`channel.repo` values (old server, or today's single always-"default" repo). */
export function repoNames(snap: Snapshot): string[] {
  const repos = snap.repos ?? [];
  if (repos.length > 0) return repos.map((r) => r.name);
  return [...new Set(snap.channels.map((c) => c.repo ?? "default"))];
}

export function channelsOfRepo(snap: Snapshot, repo: string): ChannelView[] {
  return snap.channels.filter((c) => (c.repo ?? "default") === repo);
}

/** `repo`'s own `RepoView`, or one synthesised from the snapshot's top-level fields when the
 * server predates `repos` (or this is the implicit "default" repo of a single-repo server) —
 * so every caller can read `.promote`/`.promote_candidate` the same way either way. */
export function resolveRepo(snap: Snapshot, repo: string): RepoView {
  return (
    (snap.repos ?? []).find((r) => r.name === repo) ?? {
      name: repo,
      hosts: snap.hosts.filter((h) => (h.repo ?? "default") === repo).length,
      state: "ok",
      heads: {},
      promote: snap.promote,
      promote_candidate: snap.promote_candidate,
    }
  );
}

/** A repo's state line ("eval failed: <nix error>") as its short name and the error; null when
 * the repo is ok. */
export function repoState(state: string): { summary: string; detail: string | null } | null {
  if (state === "ok") return null;
  const at = state.indexOf(": ");
  return at < 0 ? { summary: state, detail: null } : { summary: state.slice(0, at), detail: state.slice(at + 2) };
}

export function findChannel(snap: Snapshot, repo: string, channel: string): ChannelView | null {
  return channelsOfRepo(snap, repo).find((c) => c.name === channel) ?? null;
}

/** The channel to show for `repo` when none is named: its promote target when it has one and
 * the target is really one of its channels, else its first channel; null with no channels. */
export function defaultChannelOfRepo(snap: Snapshot, repo: string): string | null {
  const channels = channelsOfRepo(snap, repo);
  if (channels.length === 0) return null;
  const r = resolveRepo(snap, repo);
  return r.promote && channels.some((c) => c.name === r.promote!.to) ? r.promote.to : channels[0].name;
}

/** The (repo, channel) to show when the route names none: the first repo that has channels, at
 * its own default channel. */
export function defaultRepoChannel(snap: Snapshot): RepoChannel | null {
  for (const repo of repoNames(snap)) {
    const channel = defaultChannelOfRepo(snap, repo);
    if (channel !== null) return { repo, channel };
  }
  return null;
}

/** `repo`'s own recent build history, newest first (already the order the server sends) — the
 * "last ~20 commits" the rail draws, never the full unbounded git log. Every channel of one
 * repo shares this same list: promote only fast-forwards within a repo, so `stable`'s head is
 * always an older commit in the same line as `unstable`'s. */
export function repoBuilds(builds: BuildView[], repo: string): BuildView[] {
  return builds.filter((b) => (b.repo ?? "default") === repo);
}

export function repoHosts(hosts: HostView[], repo: string): HostView[] {
  return hosts.filter((h) => (h.repo ?? "default") === repo);
}

/** The hosts (of any channel in the repo) that run exactly this commit — a commit's pins are
 * repo-wide, not channel-scoped, since the repo's hosts all share the one commit log. */
export function hostsAt(hosts: HostView[], commit: string): HostView[] {
  return hosts.filter((h) => h.running !== null && stripDirty(h.running) === commit);
}

/** Hosts running a commit older than the visible `builds` window — named, not invented (brief's
 * "reality check": a host 31 commits behind a 20-row window still shows its behind count; the
 * rail does not try to draw commits older than `/api/builds/recent` returned). Only a host the
 * server says is behind: an unknown commit or distance says nothing about age. */
export function orphanHosts(hosts: HostView[], repo: string, builds: BuildView[]): HostView[] {
  const shown = new Set(builds.map((b) => b.commit));
  return repoHosts(hosts, repo).filter(
    (h) => h.running !== null && h.running !== "unknown" && (h.behind ?? 0) > 0 && !shown.has(stripDirty(h.running)),
  );
}

/** Whether an apply on `channel` of `repo` has to wait: the builder is on its head right now. */
export function headBuilding(channels: ChannelView[], repo: string, channel: string): boolean {
  const view = channels.find((c) => (c.repo ?? "default") === repo && c.name === channel);
  return view?.build?.state === "building" && view.build.commit === view.head;
}

export type HostProblem = { tone: "bad" | "warn"; text: string };

/** What about a machine should catch the eye in the rail, the worst of it; null when nothing.
 * A failed apply always does. A workstation that is off is quiet (someone turned it off); a
 * server that is off is not. */
export function hostProblem(h: HostView): HostProblem | null {
  if (h.last_apply?.state === "failed") return { tone: "bad", text: "apply failed" };
  if (h.online === "off" && h.role !== "workstation") return { tone: "bad", text: "offline" };
  if (h.last_apply?.state === "skipped") return { tone: "warn", text: "apply skipped" };
  if (h.online === "agent_unreachable") return { tone: "warn", text: "agent not answering" };
  return null;
}

export type BuildKind = "building" | "ok" | "failed" | "cached";

/** A channel as `building` and `cached_for` name it (the server's `ChannelKey`): bare for the
 * repo "default", else "repo:channel". */
export function channelKey(repo: string, channel: string): string {
  return repo === "default" ? channel : `${repo}:${channel}`;
}

export function isBuildingFor(b: BuildView, repo: string, channel: string): boolean {
  return b.building.includes(channelKey(repo, channel));
}

/** A channel key for a card that already names `repo`. */
export function channelLabel(key: string, repo: string | undefined): string {
  return repo !== undefined && key.startsWith(`${repo}:`) ? key.slice(repo.length + 1) : key;
}

/** A build row's own glyph: building for this channel right now, failed if any host failed, ok
 * with results, else "cached" (in the history, but the builder has no result for it). */
export function buildKind(b: BuildView, repo: string, channel: string): BuildKind {
  if (isBuildingFor(b, repo, channel)) return "building";
  if (b.hosts.some((h) => !h.ok)) return "failed";
  if (b.hosts.length > 0) return "ok";
  return "cached";
}

/** The builds above the one a host runs, inside the visible window. Not the commits it is
 * missing: the rows are build results in the order written, not git history. `reachesRunning`
 * is false when the running commit has no row, so there may be more than are shown. Never more
 * than `behind`, and none for a host whose commit or distance is unknown. */
export function newerBuilds(
  builds: BuildView[],
  repo: string,
  host: Pick<HostView, "running" | "behind">,
): { builds: BuildView[]; reachesRunning: boolean } {
  const { running, behind } = host;
  if (running === null || running === "unknown" || behind === null || behind <= 0)
    return { builds: [], reachesRunning: false };
  const rows = repoBuilds(builds, repo);
  const at = rows.findIndex((b) => b.commit === stripDirty(running));
  return { builds: rows.slice(0, at < 0 ? behind : Math.min(at, behind)), reachesRunning: at >= 0 };
}
