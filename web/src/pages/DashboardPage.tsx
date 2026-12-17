import { ApplyLogSheet } from "@/components/fleet/ApplyLogSheet";
import { AuditList } from "@/components/fleet/AuditList";
import { ChannelStrip } from "@/components/fleet/ChannelStrip";
import { GroupToggle } from "@/components/fleet/GroupToggle";
import { HostTable } from "@/components/fleet/HostTable";
import { UpdatesCard } from "@/components/fleet/UpdatesCard";
import { StatTile } from "@/components/fleet/StatTile";
import { PageShell } from "@/components/layout/PageShell";
import { Section } from "@/components/layout/Section";
import { useAudit, useUpdates } from "@/connection/hooks";
import { Applied, Attention, Audit, Building, Channel, Machines } from "@/icons";
import { cn } from "@/lib/cn";
import { fleetCounts } from "@/lib/format";
import { useGroupMode } from "@/lib/groupMode";
import { useNow } from "@/lib/time";
import type { RepoView } from "@/bindings/RepoView";
import type { Snapshot } from "@/bindings/Snapshot";

/** The dashboard: composes the sections; data comes from `connection/hooks`. */
export function DashboardPage() {
  const audit = useAudit();
  const now = useNow(15_000);
  return (
    <PageShell route="fleet" loading="Loading machines" after={<ApplyLogSheet now={now} />}>
      {(snap) => {
        const repos = snap.repos ?? [];
        return (
          <>
            <Stats snap={snap} />
            {repos.length > 1 ? (
              <RepoSections repos={repos} snap={snap} now={now} />
            ) : (
              <>
                <Channels snap={snap} now={now} />
                <MachinesSection snap={snap} now={now} />
              </>
            )}
            <Section title="Audit" icon={Audit}>
              <AuditList events={audit} now={now} />
            </Section>
          </>
        );
      }}
    </PageShell>
  );
}

function Stats({ snap }: { snap: Snapshot }) {
  const c = fleetCounts(snap.hosts);
  return (
    <section aria-label="Fleet summary" className="grid grid-cols-2 gap-3 min-[900px]:grid-cols-4">
      <StatTile icon={Machines} tone="accent" value={c.total} label={c.total === 1 ? "machine" : "machines"} />
      <StatTile icon={Applied} tone="ok" value={c.upToDate} label="up to date" />
      <StatTile icon={Building} tone="info" value={c.updating} label="updating" spin={c.updating > 0} />
      <StatTile icon={Attention} tone="bad" value={c.attention} label="need attention" />
    </section>
  );
}

/**
 * The machines, in the sections the viewer picked: the toggle sits at the right end of the
 * heading row and the table takes the same mode, so both read one state (`useGroupMode`).
 */
function MachinesSection({ snap, now }: { snap: Snapshot; now: number }) {
  const group = useGroupMode();
  return (
    <Section title="Machines" icon={Machines} actions={<GroupToggle {...group} />}>
      <HostTable hosts={snap.hosts} now={now} promote={snap.promote} mode={group.mode} />
    </Section>
  );
}

/** The channel strip, and the software updates panel under it when software is tracked. */
function Channels({ snap, now }: { snap: Snapshot; now: number }) {
  const updates = useUpdates();
  return (
    <Section title="Channels" icon={Channel}>
      <div className="flex flex-col items-start gap-3">
        <ChannelStrip channels={snap.channels} pair={snap.promote} candidate={snap.promote_candidate} now={now} />
        {updates !== null && updates.software.length > 0 && (
          <div className="w-full">
            <UpdatesCard updates={updates} now={now} />
          </div>
        )}
      </div>
    </Section>
  );
}

/**
 * Several repos (design 6.4): one section per repo in snapshot order, each with only its own
 * channels, promote card and hosts, titled with the repo's name and state line. Software
 * updates are not scoped to a repo, so the one panel still sits above these, when there is one.
 */
function RepoSections({ repos, snap, now }: { repos: RepoView[]; snap: Snapshot; now: number }) {
  const updates = useUpdates();
  const group = useGroupMode();
  return (
    <>
      {updates !== null && updates.software.length > 0 && <UpdatesCard updates={updates} now={now} />}
      {repos.map((repo) => (
        <Section
          key={repo.name}
          title={<RepoHeading repo={repo} />}
          icon={Channel}
          label={repo.name}
          actions={<GroupToggle {...group} />}
        >
          <ChannelStrip
            channels={snap.channels.filter((c) => (c.repo ?? "default") === repo.name)}
            pair={repo.promote}
            candidate={repo.promote_candidate}
            repo={repo.name}
            now={now}
          />
          <div className="mt-4">
            <HostTable
              hosts={snap.hosts.filter((h) => (h.repo ?? "default") === repo.name)}
              now={now}
              promote={repo.promote}
              mode={group.mode}
            />
          </div>
        </Section>
      ))}
    </>
  );
}

/** A repo section's heading: its name, then its state line in amber when it is not `ok`. */
function RepoHeading({ repo }: { repo: RepoView }) {
  const ok = repo.state === "ok";
  return (
    <>
      {repo.name}
      <span
        data-repo-state
        className={cn(
          "ml-2 font-sans text-[11px] font-normal tracking-normal normal-case",
          ok ? "text-muted" : "text-warn",
        )}
      >
        {repo.state}
      </span>
    </>
  );
}
