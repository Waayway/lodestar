// The right pane: nothing selected shows the channel's own machine table (the existing
// Machines section, grouping and all); a commit or a machine selected shows its detail, with a
// back link to the channel (needed on mobile, where this pane only mounts once something is
// selected — see DashboardPage's two-pane breakpoint).
import type { BuildView } from "@/bindings/BuildView";
import type { HostView } from "@/bindings/HostView";
import type { PromoteChannels } from "@/bindings/PromoteChannels";
import { HostTable } from "@/components/fleet/HostTable";
import { GroupToggle } from "@/components/fleet/GroupToggle";
import { Section } from "@/components/layout/Section";
import { ChannelApplyPrimary } from "@/components/rail/ChannelApplyPrimary";
import { CommitDetail } from "@/components/rail/CommitDetail";
import { MachineDetail } from "@/components/rail/MachineDetail";
import { Machines } from "@/icons";
import { count } from "@/lib/format";
import { useGroupMode } from "@/lib/groupMode";
import { fleetHash, type Selection } from "@/lib/railRoute";
import { cn } from "@/lib/cn";

export function InspectorPane({
  repo,
  channel,
  pair,
  hosts,
  builds,
  selection,
  now,
  hidden,
}: {
  repo: string;
  channel: string;
  pair: PromoteChannels | null;
  /** The repo's hosts of every channel, for commit/machine detail (pins are repo-wide). */
  hosts: HostView[];
  /** The repo's recent build history, newest first, already filtered to `repo`. */
  builds: BuildView[];
  selection: Selection;
  now: number;
  hidden: boolean;
}) {
  const group = useGroupMode();
  // The Machines table stays repo-wide (every channel's hosts together, as it always has
  // been); only the apply button's own "N behind" count is scoped to this one channel, since
  // `behind` means "behind its own channel's head" and a host on another channel isn't behind
  // the one this button applies.
  const channelHosts = hosts.filter((h) => h.channel === channel);
  return (
    <div className={cn("min-w-0 flex-1", hidden && "max-[899px]:hidden")}>
      {selection.kind !== "none" && (
        <a
          href={fleetHash(repo, channel)}
          className="text-muted hover:text-fg mb-3 inline-flex items-center gap-1 text-[12.5px]"
        >
          ← back to {repo === "default" ? channel : `${repo}/${channel}`}
        </a>
      )}
      {selection.kind === "none" && (
        <>
          <div className="mb-3 flex flex-wrap items-start justify-between gap-2">
            <div className="min-w-0">
              <h1 className="m-0 truncate text-[15px] font-semibold">
                {repo === "default" ? channel : `${repo} / ${channel}`}
              </h1>
              <p className="text-muted m-0 text-[12.5px]">{count(hosts.length, "machine")}</p>
            </div>
            <ChannelApplyPrimary channel={channel} repo={repo === "default" ? undefined : repo} hosts={channelHosts} />
          </div>
          <Section title="Machines" icon={Machines} actions={<GroupToggle {...group} />}>
            <HostTable hosts={hosts} now={now} promote={pair} mode={group.mode} />
          </Section>
        </>
      )}
      {selection.kind === "commit" && (
        <CommitDetail
          repo={repo}
          channel={channel}
          commit={selection.commit}
          build={builds.find((b) => b.commit === selection.commit) ?? null}
          hosts={hosts}
          now={now}
        />
      )}
      {selection.kind === "machine" && (
        <MachineDetail
          repo={repo}
          channel={channel}
          host={hosts.find((h) => h.name === selection.name) ?? null}
          builds={builds}
          now={now}
        />
      )}
    </div>
  );
}
