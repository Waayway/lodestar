// The pieces of one machine, shared by the table row (HostRow, 900 px and up) and the card
// (HostCard, below): the same state, words and actions in two layouts.
import type { ComponentChildren } from "preact";
import { useState } from "preact/hooks";
import type { HostView } from "@/bindings/HostView";
import { ActGate } from "@/components/fleet/ActGate";
import { ChannelPill } from "@/components/fleet/ChannelPill";
import { CommitHash } from "@/components/fleet/CommitHash";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { useActions, useFleet } from "@/connection/hooks";
import { Apple, Apply, Cloud, Home, Log, Queued, Server, Workstation } from "@/icons";
import { cn } from "@/lib/cn";
import {
  activationText,
  applyBadge,
  behindLabel,
  type ChannelRole,
  checkoutFlags,
  hostStatus,
  hostTone,
  locationLabel,
  osBrand,
  runningRev,
  shortRev,
  stripDirty,
} from "@/lib/format";
import { headBuilding } from "@/lib/rail";
import { fleetHash } from "@/lib/railRoute";
import { ago, durationLabel } from "@/lib/time";
import { hostStatusStyle, hostStyle, toneStripe } from "@/lib/tones";

/**
 * The machine-kind cluster (`ICONS_ADDENDUM.md`): role, then location, then an apple for
 * darwin only — linux is the quiet default and gets no third glyph. Always neutral grey
 * (`text-faint`), never a state colour; one `aria-label` on the cluster, a `title` on each
 * glyph for mouse hover.
 */
export function MachineKindIcons({ host: h, className }: { host: HostView; className?: string }) {
  const RoleGlyph = h.role === "workstation" ? Workstation : Server;
  const roleWord = h.role === "workstation" ? "workstation" : "server";
  const { text: locationWord, away } = locationLabel(h.location);
  const LocationGlyph = away ? Cloud : Home;
  const isMac = osBrand(h.os) === "apple";
  const label = [roleWord, locationWord, isMac ? "macOS" : null].filter((x): x is string => x !== null).join(" · ");
  return (
    <span role="img" aria-label={label} className={cn("text-faint inline-flex shrink-0 items-center gap-1", className)}>
      <RoleGlyph title={roleWord} className="size-3.5" />
      <LocationGlyph title={locationWord} className="size-3.5" />
      {isMac && <Apple title="macOS" className="size-3.5" />}
    </span>
  );
}

/** The state stripe class for a machine (none when idle) and its `hostTone`. */
export function hostStripe(h: HostView): { tone: ReturnType<typeof hostTone>; className: string | undefined } {
  const tone = hostTone(h);
  const t = hostStyle[tone];
  return { tone, className: t ? toneStripe[t] : undefined };
}

export function Sub({ className, children }: { className?: string; children: ComponentChildren }) {
  return <div className={cn("text-muted mt-[3px] text-xs", className)}>{children}</div>;
}

/** The machine-kind cluster, the name (never broken, a link to the machine) and its channel. */
export function MachineIdentity({ host: h, channelRole }: { host: HostView; channelRole: ChannelRole }) {
  return (
    <div className="flex items-center gap-2">
      <div className="min-w-0">
        <div className="flex flex-wrap items-center gap-x-1.5 gap-y-1">
          <MachineKindIcons host={h} />
          <a
            href={fleetHash(h.repo ?? "default", h.channel, { kind: "machine", name: h.name })}
            className="text-fg hover:text-accent font-bold whitespace-nowrap"
          >
            {h.name}
          </a>
          <ChannelPill name={h.channel} role={channelRole} className="px-1.5 py-px text-[10px]" />
        </div>
      </div>
    </div>
  );
}

/**
 * The one line a machine's status is worth: the apply that is running, failed or was skipped,
 * else an agent that does not answer, else off, else that it is applied — with "N behind"
 * beside it when it runs an older commit and nothing is wrong. Its tooltip keeps the detail
 * the row no longer shows: the full label, the agent's message, the last apply and the last
 * activation.
 */
export function HostStatus({ host: h, now }: { host: HostView; now: number }) {
  const status = hostStatus(h, now);
  const { tone, icon: Icon, spin } = hostStatusStyle[status.tone];
  const a = h.last_apply;
  return (
    <div data-slot="host-status" className="flex min-w-0 flex-wrap items-center gap-x-1.5 gap-y-1">
      <Tooltip>
        <TooltipTrigger asChild>
          <span tabIndex={0} className="inline-flex max-w-full min-w-0">
            {/* Off is the quiet case: muted text, not a badge that draws the eye. */}
            {/* `data-status`, not `data-state`: the tooltip trigger around it owns that one. */}
            {status.tone === "off" ? (
              <span
                data-status={status.tone}
                className="text-muted inline-flex min-w-0 items-center gap-1.5 whitespace-normal"
              >
                <Icon aria-hidden="true" className="size-3.5 shrink-0" />
                <span className="min-w-0">{status.text}</span>
              </span>
            ) : (
              <Badge tone={tone} data-status={status.tone} className="whitespace-normal">
                <Icon aria-hidden="true" className={spin ? "animate-spin" : undefined} />
                <span className="min-w-0">{status.text}</span>
              </Badge>
            )}
          </span>
        </TooltipTrigger>
        <TooltipContent className="flex max-w-sm flex-col gap-1">
          <span>{applyBadge(a, h.checkout?.flake_path ?? null).text}</span>
          {a?.message && a.state !== "ok" && <span className="font-mono">{a.message}</span>}
          <span>Behind: {behindLabel(h.behind)}</span>
          {a && (
            <span className="font-mono">
              {shortRev(a.commit)}
              {a.started_at !== null && ` · ${ago(a.started_at, now)} · ${durationLabel(a.started_at, a.finished_at, now)}`}
            </span>
          )}
          <span>
            Last activation: <ActivationLine host={h} now={now} />
          </span>
        </TooltipContent>
      </Tooltip>
      {status.behind !== null && (
        <span className="text-faint font-mono text-[10.5px] whitespace-nowrap">{status.behind}</span>
      )}
    </div>
  );
}

/** The running commit (and "dirty"), with the checkout line under it (may wrap). */
export function RunningInfo({ host: h }: { host: HostView }) {
  const c = h.checkout;
  const flags = c ? checkoutFlags(c, h.running) : [];
  const running = runningRev(h.running);
  return (
    <>
      {running === null ? (
        <span className="text-muted">unknown</span>
      ) : (
        <div className="flex items-center gap-1.5">
          <CommitHash rev={stripDirty(running)} />
          {h.running_dirty && (
            <span className="bg-warn-soft text-warn rounded-full px-1.5 py-px text-[11px] font-semibold">
              dirty
            </span>
          )}
        </div>
      )}
      {c === null ? (
        <Sub>checkout unknown</Sub>
      ) : (
        <Sub>
          <span className="font-mono">
            {c.branch ?? "detached"}
            {c.head && <> @ {shortRev(c.head)}</>}
          </span>
          {" · "}
          {flags.length === 0
            ? "clean"
            : flags.map((f, i) => (
                <span key={f.text} className={cn(f.warn && "text-warn font-medium")}>
                  {i > 0 && " · "}
                  {f.text}
                </span>
              ))}
        </Sub>
      )}
    </>
  );
}

/** The last activation as a line: "2h ago · f63ae42 · Lodestar apply · gen 11". */
export function ActivationLine({ host: h, now }: { host: HostView; now: number }) {
  return (
    <span>
      {h.last_activation === null ? "none recorded" : activationText(h.last_activation, now)}
    </span>
  );
}

/**
 * When the last apply ran, in mono so the column reads like a ledger, and a note while one is
 * queued for a machine that cannot take it yet. What the apply did is in `HostStatus`, whose
 * tooltip also carries its commit and how long it ran.
 */
export function LastApplyInfo({ host: h, now }: { host: HostView; now: number }) {
  const a = h.last_apply;
  // The server re-sends a desired apply the agent never got once the host answers again.
  // While the host is on, a fresh press is simply in flight; that isn't worth a line.
  const queued = h.online !== "on" && h.desired_apply_id !== null && a?.apply_id !== h.desired_apply_id;
  return (
    <>
      <span className="text-faint font-mono text-[11px] whitespace-nowrap">
        {a === null ? "never" : a.started_at === null ? "unknown" : ago(a.started_at, now)}
      </span>
      {queued && (
        <Sub className="text-info flex items-center gap-1">
          <Queued aria-hidden="true" className="size-3.5 shrink-0" />
          {h.online === "off" ? `Queued: sent when ${h.name} comes online` : "Queued: sent when the agent answers"}
        </Sub>
      )}
    </>
  );
}

/**
 * Show the last apply's log, and apply newest. `wide` stretches the apply button (cards).
 * In a list of machines it is a quiet ghost button; `primary` (a machine's own view) fills it
 * while the machine is not up to date.
 */
export function HostActions({
  host: h,
  wide = false,
  primary = false,
}: {
  host: HostView;
  wide?: boolean;
  primary?: boolean;
}) {
  const { applyHost, showLog } = useActions();
  const { snapshot } = useFleet();
  const [sending, setSending] = useState(false);
  const applying = h.last_apply?.state === "running";
  // The server answers an apply only once the head is built; darwin hosts are never built.
  const waits = h.os !== "darwin" && headBuilding(snapshot?.channels ?? [], h.repo ?? "default", h.channel);
  async function apply() {
    setSending(true);
    try {
      await applyHost(h.name);
    } finally {
      setSending(false);
    }
  }
  return (
    <div className={cn("flex gap-1.5", wide ? "w-full" : "justify-end")}>
      {h.last_apply && (
        <Button
          variant="outline"
          size="icon-sm"
          aria-label={`Show log for ${h.name}`}
          title="Show log"
          onClick={() => showLog(h.name, h.last_apply!.apply_id)}
        >
          <Log aria-hidden="true" />
        </Button>
      )}
      <ActGate className={wide ? "flex flex-1" : "inline-flex"}>
        {(gate) => (
          <Button
            size="sm"
            variant={!primary ? "ghost" : h.behind === 0 ? "outline" : "default"}
            disabled={sending || applying || gate.disabled}
            title={gate.title ?? "Apply newest"}
            onClick={gate.disabled ? undefined : apply}
            className={cn(wide && "flex-1", !primary && "border-line text-muted hover:text-fg")}
          >
            <Apply aria-hidden="true" />
            {/* A table row is narrow just above 900 px: the icon alone, so it fits. */}
            <span className={cn(!wide && !primary && !sending && !applying && "max-[1000px]:sr-only")}>
              {sending ? (waits ? "Waiting for build" : "Sending") : applying ? "Applying" : "Apply newest"}
            </span>
          </Button>
        )}
      </ActGate>
    </div>
  );
}
