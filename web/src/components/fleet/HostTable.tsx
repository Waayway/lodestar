import { Fragment } from "preact";
import type { HostView } from "@/bindings/HostView";
import type { PromoteChannels } from "@/bindings/PromoteChannels";
import { HostCard } from "@/components/fleet/HostCard";
import { HostRow } from "@/components/fleet/HostRow";
import { EmptyState } from "@/components/layout/EmptyState";
import { Table, TableBody, TableHead, TableHeader, TableRow } from "@/components/ui/table";
import { channelRole, type GroupMode, type HostGroup, groupHosts } from "@/lib/format";
import { hostGroupTone, toneText } from "@/lib/tones";

/**
 * Every machine in sections, as `mode` cuts them up — by status (what needs attention first,
 * then updating, off and ok) or by what the machine is — and by channel then name inside a
 * section (`groupHosts`). A four-column table from 900 px, a list of cards below; neither
 * scrolls sideways, CSS shows the one that fits. Both layouts take the same sections in the
 * same order.
 */
export function HostTable({
  hosts,
  now,
  promote,
  mode,
}: {
  hosts: HostView[];
  now: number;
  promote: PromoteChannels | null;
  mode: GroupMode;
}) {
  if (hosts.length === 0) return <EmptyState title="No machines yet." />;
  const groups = groupHosts(hosts, mode);
  return (
    <>
      <Table data-layout="table" boxClassName="hidden min-[900px]:block">
        <TableHeader>
          <TableRow>
            <TableHead>Machine</TableHead>
            <TableHead>Status</TableHead>
            <TableHead>Last apply</TableHead>
            <TableHead>
              <span className="sr-only">Actions</span>
            </TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {groups.map((group) => (
            <Fragment key={group.key}>
              <TableRow data-group={group.key}>
                <TableHead colSpan={4} scope="colgroup">
                  <GroupLabel group={group} />
                </TableHead>
              </TableRow>
              {group.hosts.map((h) => (
                <HostRow key={h.name} host={h} now={now} channelRole={channelRole(h.channel, promote)} />
              ))}
            </Fragment>
          ))}
        </TableBody>
      </Table>
      <div data-layout="cards" className="flex flex-col gap-4 min-[900px]:hidden">
        {groups.map((group) => (
          <section key={group.key} data-group={group.key}>
            <h3 className="font-sans tracking-label text-faint mt-0 mb-2 px-0.5 text-[10.5px] font-bold uppercase">
              <GroupLabel group={group} />
            </h3>
            <ul className="m-0 flex list-none flex-col gap-3 p-0">
              {group.hosts.map((h) => (
                <HostCard key={h.name} host={h} now={now} channelRole={channelRole(h.channel, promote)} />
              ))}
            </ul>
          </section>
        ))}
      </div>
    </>
  );
}

/** A section's heading: its name in its own tone, then how many machines are in it. */
function GroupLabel({ group }: { group: HostGroup }) {
  return (
    <>
      <span className={toneText[hostGroupTone[group.key]]}>{group.label}</span>
      <span className="text-faint"> · {group.hosts.length}</span>
    </>
  );
}
