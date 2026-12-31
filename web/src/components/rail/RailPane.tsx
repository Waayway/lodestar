// The left pane: the selected channel's recent commit history, newest first, with the channel
// head's live build state, machines that need a look called out (`hostProblem`), and a promote
// foot when this repo has something ready to ship. DIRECTION.md's rail, ported to Tailwind.
import type { BuildView } from "@/bindings/BuildView";
import type { ChannelView } from "@/bindings/ChannelView";
import type { HostView } from "@/bindings/HostView";
import type { PromoteChannels } from "@/bindings/PromoteChannels";
import { PromoteDialog } from "@/components/fleet/PromoteDialog";
import { CommitHash } from "@/components/fleet/CommitHash";
import { ChannelApplyPrimary } from "@/components/rail/ChannelApplyPrimary";
import { ChannelSwitcher } from "@/components/rail/ChannelSwitcher";
import { CommitRow } from "@/components/rail/CommitRow";
import { useBuildProgress } from "@/connection/hooks";
import { Attention, Building, Failed } from "@/icons";
import { buildKind, hostProblem, hostsAt, isBuildingFor, orphanHosts } from "@/lib/rail";
import type { Selection } from "@/lib/railRoute";
import { goToFleet } from "@/lib/railRoute";
import { cn } from "@/lib/cn";
import { durationLabel } from "@/lib/time";

export function RailPane({
  repo,
  channel,
  channels,
  channelView,
  builds,
  historyNote = null,
  hosts,
  pair,
  candidate,
  promoteBlocked,
  selection,
  now,
  hidden,
}: {
  repo: string;
  channel: string;
  /** Every channel this repo has, for the switcher. */
  channels: ChannelView[];
  channelView: ChannelView | null;
  /** This repo's recent build history, newest first. */
  builds: BuildView[];
  /** Why there is no history to show (loading, or it failed); null once it has arrived. */
  historyNote?: string | null;
  /** This repo's hosts (any of its channels: a commit's pins are repo-wide). */
  hosts: HostView[];
  pair: PromoteChannels | null;
  candidate: string | null;
  /** Why the candidate cannot be promoted yet. */
  promoteBlocked?: string;
  selection: Selection;
  now: number;
  hidden: boolean;
}) {
  const headBuild = channelView?.head ? (builds.find((b) => b.commit === channelView.head) ?? null) : null;
  const building = headBuild !== null && isBuildingFor(headBuild, repo, channel);
  const progress = useBuildProgress(building ? headBuild!.commit : null);
  const problems = hosts
    .flatMap((h) => {
      const problem = hostProblem(h);
      return problem === null ? [] : [{ h, ...problem }];
    })
    .sort((a, b) => a.tone.localeCompare(b.tone));
  const orphans = builds.length === 0 ? [] : orphanHosts(hosts, repo, builds);
  const repoArg = repo === "default" ? undefined : repo;
  // `behind` means "behind its own channel's head", so the mobile apply button's count stays
  // scoped to this channel's own hosts even though `hosts` (pins, problems) is repo-wide.
  const channelHosts = hosts.filter((h) => h.channel === channel);

  return (
    <div
      className={cn(
        "border-line bg-panel flex min-w-0 flex-col overflow-hidden rounded-md border min-[900px]:w-[380px] min-[900px]:shrink-0",
        hidden && "max-[900px]:hidden",
      )}
    >
      <ChannelSwitcher channels={channels} active={channel} repo={repo} />
      <div className="border-line flex flex-col gap-2 border-b p-3">
        <div className="flex items-start justify-between gap-2">
          <div className="min-w-0">
            <div className="truncate text-[13px] font-semibold">
              {repo === "default" ? channel : `${repo} / ${channel}`}
            </div>
            {channelView?.head ? (
              <div className="text-faint mt-0.5 flex items-center gap-1.5 text-[11.5px]">
                head <CommitHash rev={channelView.head} className="bg-transparent px-0 py-0 text-[11.5px]" />
              </div>
            ) : (
              <div className="text-faint mt-0.5 text-[11.5px]">no head</div>
            )}
          </div>
          <ChannelApplyPrimary channel={channel} repo={repoArg} hosts={channelHosts} className="min-[900px]:hidden" />
        </div>
        {building && (
          <button
            type="button"
            onClick={() => goToFleet(repo, channel, { kind: "commit", commit: headBuild!.commit })}
            className="bg-info-soft text-info flex items-center gap-2 rounded-sm px-2 py-1.5 text-left text-[12px] font-medium"
          >
            <Building aria-hidden="true" className="size-3.5 animate-spin" />
            {progress !== null
              ? `building · ${progress.phase} · ${durationLabel(progress.phase_started_at, null, now)}`
              : "building…"}
          </button>
        )}
        {problems.map(({ h, tone, text }) => (
          <button
            key={h.name}
            type="button"
            data-problem={h.name}
            onClick={() => goToFleet(repo, channel, { kind: "machine", name: h.name })}
            className={cn(
              "flex items-center gap-2 rounded-sm px-2 py-1.5 text-left text-[12px] font-medium",
              tone === "bad" ? "bg-bad-soft text-bad" : "bg-warn-soft text-warn",
            )}
          >
            {tone === "bad" ? (
              <Failed aria-hidden="true" className="size-3.5 shrink-0" />
            ) : (
              <Attention aria-hidden="true" className="size-3.5 shrink-0" />
            )}
            <span className="min-w-0 truncate">{h.name} — {text}</span>
          </button>
        ))}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto">
        {orphans.length > 0 && (
          <p className="text-faint border-line border-b px-3 py-2 text-[11px]">
            {orphans.length} machine{orphans.length === 1 ? "" : "s"} running a commit older than this history —{" "}
            {orphans.map((h) => h.name).join(", ")}
          </p>
        )}
        {builds.length === 0 ? (
          <p className="text-muted px-3 py-8 text-center text-[12.5px] break-words">{historyNote ?? "No build history yet."}</p>
        ) : (
          builds.map((b) => (
            <CommitRow
              key={b.commit}
              build={b}
              kind={buildKind(b, repo, channel)}
              pinned={hostsAt(hosts, b.commit)}
              selected={selection.kind === "commit" && selection.commit === b.commit}
              now={now}
              onSelect={() => goToFleet(repo, channel, { kind: "commit", commit: b.commit })}
            />
          ))
        )}
      </div>
      {pair && candidate !== null && (
        <div className="border-line border-t p-3">
          <PromoteDialog
            candidate={candidate}
            pair={pair}
            channels={channels}
            repo={repoArg}
            blocked={promoteBlocked}
          />
        </div>
      )}
    </div>
  );
}
