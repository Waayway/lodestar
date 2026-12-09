import type { HostView } from "@/bindings/HostView";
import { HostActions, HostStatus, hostStripe, LastApplyInfo, MachineIdentity } from "@/components/fleet/HostParts";
import { TableCell, TableRow } from "@/components/ui/table";
import type { ChannelRole } from "@/lib/format";

/**
 * One machine in the table (900 px and up): four columns and the actions. The row carries the
 * one fact that matters now; the running commit, the checkout and the tracked software are on
 * the card layout and in the status tooltip.
 */
export function HostRow({
  host: h,
  now,
  channelRole,
}: {
  host: HostView;
  now: number;
  /** How the machine's channel pill is drawn (see `channelRole`). */
  channelRole: ChannelRole;
}) {
  const stripe = hostStripe(h);
  return (
    <TableRow data-tone={stripe.tone} data-host={h.name}>
      <TableCell className={stripe.className}>
        <MachineIdentity host={h} channelRole={channelRole} />
      </TableCell>
      <TableCell className="max-w-[260px]">
        <HostStatus host={h} now={now} />
      </TableCell>
      <TableCell>
        <LastApplyInfo host={h} now={now} />
      </TableCell>
      <TableCell>
        <HostActions host={h} />
      </TableCell>
    </TableRow>
  );
}
