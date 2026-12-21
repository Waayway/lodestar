import type { BuildView } from "@/bindings/BuildView";
import type { Snapshot } from "@/bindings/Snapshot";
import { ApplyLogSheet } from "@/components/fleet/ApplyLogSheet";
import { AuditList } from "@/components/fleet/AuditList";
import { UpdatesCard } from "@/components/fleet/UpdatesCard";
import { EmptyState } from "@/components/layout/EmptyState";
import { PageShell } from "@/components/layout/PageShell";
import { Section } from "@/components/layout/Section";
import { InspectorPane } from "@/components/rail/InspectorPane";
import { RailPane } from "@/components/rail/RailPane";
import { useAudit, useRecentBuilds, useUpdates } from "@/connection/hooks";
import { Audit } from "@/icons";
import { cn } from "@/lib/cn";
import {
  channelsOfRepo,
  defaultChannelOfRepo,
  defaultRepoChannel,
  findChannel,
  repoBuilds,
  repoHosts,
  repoNames,
  resolveRepo,
} from "@/lib/rail";
import { goToFleet, useFleetRoute } from "@/lib/railRoute";
import { useNow } from "@/lib/time";

/**
 * The dashboard: the commit rail (left) and its inspector (right) for one selected (repo,
 * channel) at a time — "the commit is the unit" (design "Rail", `DIRECTION.md`). Replaces the
 * old Channels/Machines sections; Audit and tracked software stay below, unscoped to a channel.
 */
export function DashboardPage() {
  const { view: builds } = useRecentBuilds();
  const audit = useAudit();
  const updates = useUpdates();
  const now = useNow(15_000);
  return (
    <PageShell route="fleet" loading="Loading machines" after={<ApplyLogSheet now={now} />}>
      {(snap) => (
        <>
          <FleetRail snap={snap} builds={builds?.builds ?? []} now={now} />
          {updates !== null && updates.software.length > 0 && <UpdatesCard updates={updates} now={now} />}
          <Section title="Audit" icon={Audit}>
            <AuditList events={audit} now={now} />
          </Section>
        </>
      )}
    </PageShell>
  );
}

/** Resolves which (repo, channel) the route names (falling back to the snapshot's default) and
 * renders the rail + inspector for it, with a repo switcher above when there is more than one. */
function FleetRail({ snap, builds, now }: { snap: Snapshot; builds: BuildView[]; now: number }) {
  const route = useFleetRoute();
  const repos = repoNames(snap);
  const fallback = defaultRepoChannel(snap);
  const repo = route.repo !== null && repos.includes(route.repo) ? route.repo : fallback?.repo;
  const channel =
    repo !== undefined && route.channel !== null && findChannel(snap, repo, route.channel) !== null
      ? route.channel
      : repo !== undefined
        ? defaultChannelOfRepo(snap, repo)
        : null;
  if (repo === undefined || channel === null || channel === undefined)
    return <EmptyState title="No channels yet." />;

  const repoView = resolveRepo(snap, repo);
  const channels = channelsOfRepo(snap, repo);
  const channelView = findChannel(snap, repo, channel);
  const hosts = repoHosts(snap.hosts, repo);
  const repoBuildsList = repoBuilds(builds, repo);

  return (
    <div className="flex flex-col gap-3">
      {repos.length > 1 && <RepoSwitcher snap={snap} repos={repos} active={repo} />}
      <div className="flex min-w-0 flex-col gap-3 md:flex-row md:items-start">
        <RailPane
          repo={repo}
          channel={channel}
          channels={channels}
          channelView={channelView}
          builds={repoBuildsList}
          hosts={hosts}
          pair={repoView.promote}
          candidate={repoView.promote_candidate}
          selection={route.selection}
          now={now}
          hidden={route.selection.kind !== "none"}
        />
        <InspectorPane
          repo={repo}
          channel={channel}
          pair={repoView.promote}
          hosts={hosts}
          builds={repoBuildsList}
          selection={route.selection}
          now={now}
          hidden={route.selection.kind === "none"}
        />
      </div>
    </div>
  );
}

/** Which repo's rail is shown, for a server managing several. Jumps to that repo's own default
 * channel (its promote target, else its first). */
function RepoSwitcher({ snap, repos, active }: { snap: Snapshot; repos: string[]; active: string }) {
  return (
    <div role="tablist" aria-label="Repo" className="flex gap-1.5">
      {repos.map((name) => {
        const channel = defaultChannelOfRepo(snap, name);
        const state = resolveRepo(snap, name).state;
        return (
          <button
            key={name}
            type="button"
            role="tab"
            aria-selected={name === active}
            data-repo={name}
            onClick={() => channel !== null && goToFleet(name, channel)}
            className={cn(
              "rounded-full border px-2.5 py-1 text-[11.5px] font-semibold",
              name === active ? "border-accent text-accent bg-accent-soft" : "border-line text-muted hover:text-fg",
            )}
          >
            {name}
            {state !== "ok" && (
              <span data-repo-state className="text-warn ml-1.5 font-normal normal-case">
                {state}
              </span>
            )}
          </button>
        );
      })}
    </div>
  );
}
