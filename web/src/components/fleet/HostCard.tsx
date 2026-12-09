import type { ComponentChildren } from "preact";
import type { HostView } from "@/bindings/HostView";
import { BehindCount } from "@/components/fleet/BehindCount";
import {
  ActivationLine,
  HostActions,
  HostStatus,
  hostStripe,
  LastApplyInfo,
  MachineIdentity,
  RunningInfo,
} from "@/components/fleet/HostParts";
import { OnlineState } from "@/components/fleet/OnlineState";
import { VersionsCell } from "@/components/fleet/VersionsCell";
import { useUpdates } from "@/connection/hooks";
import { cn } from "@/lib/cn";
import type { ChannelRole } from "@/lib/format";

/**
 * One machine as a card (below 900 px): the row's status on top, then everything the dense
 * table leaves out — the running commit and checkout, how far behind it is, the tracked
 * software, when it last applied and when it last switched — and the actions last.
 */
export function HostCard({
  host: h,
  now,
  channelRole,
}: {
  host: HostView;
  now: number;
  channelRole: ChannelRole;
}) {
  const stripe = hostStripe(h);
  const software = useUpdates()?.software ?? [];
  return (
    <li
      data-tone={stripe.tone}
      data-host={h.name}
      className={cn("border-line bg-panel flex min-w-0 flex-col gap-3 rounded-md border p-4", stripe.className)}
    >
      <div className="flex flex-wrap items-start justify-between gap-x-3 gap-y-2">
        <MachineIdentity host={h} channelRole={channelRole} />
        <HostStatus host={h} now={now} />
      </div>
      <dl className="m-0 grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-2.5">
        <Field label="Online">
          <OnlineState host={h} now={now} className="whitespace-normal" />
        </Field>
        <Field label="Running">
          <RunningInfo host={h} />
        </Field>
        <Field label="Behind">
          <BehindCount behind={h.behind} />
        </Field>
        {Object.keys(h.versions).length > 0 && (
          <Field label="Software">
            <VersionsCell versions={h.versions} software={software} />
          </Field>
        )}
        <Field label="Last apply">
          <LastApplyInfo host={h} now={now} />
        </Field>
        <Field label="Last activation">
          <span className="text-[13px]">
            <ActivationLine host={h} now={now} />
          </span>
        </Field>
      </dl>
      <HostActions host={h} wide />
    </li>
  );
}

function Field({ label, children }: { label: string; children: ComponentChildren }) {
  return (
    <>
      <dt className="text-faint font-sans tracking-label pt-0.5 text-[10.5px] font-bold uppercase">{label}</dt>
      <dd className="m-0 min-w-0">{children}</dd>
    </>
  );
}
