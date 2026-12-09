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
import { fleetCounts } from "@/lib/format";
import { useGroupMode } from "@/lib/groupMode";
import { useNow } from "@/lib/time";
import type { Snapshot } from "@/bindings/Snapshot";

/** The dashboard: composes the sections; data comes from `connection/hooks`. */
export function DashboardPage() {
  const audit = useAudit();
  const now = useNow(15_000);
  return (
    <PageShell route="fleet" loading="Loading machines" after={<ApplyLogSheet now={now} />}>
      {(snap) => (
        <>
          <Stats snap={snap} />
          <Channels snap={snap} now={now} />
          <MachinesSection snap={snap} now={now} />
          <Section title="Audit" icon={Audit}>
            <AuditList events={audit} now={now} />
          </Section>
        </>
      )}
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
        <ChannelStrip channels={snap.channels} pair={snap.promote} candidate={snap.promote_candidate} />
        {updates !== null && updates.software.length > 0 && (
          <div className="w-full">
            <UpdatesCard updates={updates} now={now} />
          </div>
        )}
      </div>
    </Section>
  );
}
