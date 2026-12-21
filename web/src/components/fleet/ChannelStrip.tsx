import { useState } from "preact/hooks";
import type { ChannelView } from "@/bindings/ChannelView";
import type { PromoteChannels } from "@/bindings/PromoteChannels";
import { ActGate } from "@/components/fleet/ActGate";
import { ChannelPill } from "@/components/fleet/ChannelPill";
import { CommitHash } from "@/components/fleet/CommitHash";
import { PromoteDialog } from "@/components/fleet/PromoteDialog";
import { Button } from "@/components/ui/button";
import { useActions, useBuildProgress } from "@/connection/hooks";
import { Apply } from "@/icons";
import { channelRole } from "@/lib/format";
import { durationLabel } from "@/lib/time";

/**
 * The channels as one strip, sized to its content: each channel's pill and the commit at its
 * head, a pulsing dot while the builder is working on that head (with the live phase and how
 * long it has been in it, once the in-memory tracker has something to say), and the Promote
 * button between the promote pair when there is something to promote.
 */
export function ChannelStrip({
  channels,
  pair,
  candidate,
  repo,
  now,
}: {
  channels: ChannelView[];
  pair: PromoteChannels | null;
  /** The commit on `pair.from` that `pair.to` can fast-forward to, if any. */
  candidate: string | null;
  /** Which repo's own route the Promote button posts to; unset for the old unscoped route. */
  repo?: string;
  now: number;
}) {
  const from = pair && channels.find((c) => c.name === pair.from);
  const to = pair && channels.find((c) => c.name === pair.to);
  // Only the promote pair gets the arrows and the button; any other channel follows it.
  const paired = pair && from && to;
  const rest = paired ? channels.filter((c) => c !== from && c !== to) : channels;
  return (
    <div
      className="border-line bg-panel inline-flex max-w-full flex-wrap items-center gap-x-2.5 gap-y-2 rounded-md border px-3 py-[7px]"
      title={paired ? `${pair.from} → ${pair.to}` : undefined}
    >
      {paired && (
        <>
          <Head channel={from} pair={pair} now={now} repo={repo} />
          <Arrow />
          {candidate !== null ? (
            <PromoteDialog candidate={candidate} pair={pair} channels={channels} repo={repo} />
          ) : (
            <span className="text-faint text-[11.5px]">nothing to promote</span>
          )}
          <Arrow />
          <Head channel={to} pair={pair} now={now} repo={repo} />
        </>
      )}
      {rest.map((c, i) => (
        <span key={`${c.repo ?? ""}:${c.name}`} className="inline-flex items-center gap-2.5">
          {(paired || i > 0) && <Separator />}
          <Head channel={c} pair={pair} now={now} repo={repo} />
        </span>
      ))}
    </div>
  );
}

/** A channel's pill, the commit at its head, the build dot while the builder works, and a
 * quiet "Apply newest" action (`applyChannel`) — ghost, never the row's only loud thing. */
function Head({
  channel: c,
  pair,
  now,
  repo,
}: {
  channel: ChannelView;
  pair: PromoteChannels | null;
  now: number;
  repo?: string;
}) {
  const building = c.build?.state === "building";
  const progress = useBuildProgress(building ? c.build!.commit : null);
  return (
    <span data-channel={c.name} className="inline-flex items-center gap-2">
      <ChannelPill name={c.name} role={channelRole(c.name, pair)} className="px-2 py-[3px] text-[11px] font-bold" />
      {c.head === null ? (
        <span className="text-faint text-[11.5px]">no head</span>
      ) : (
        <CommitHash rev={c.head} className="text-muted bg-transparent px-0 py-0 text-[12px]" />
      )}
      {building && (
        <span className="inline-flex items-center gap-1.5">
          <span
            aria-hidden="true"
            data-build="building"
            className="bg-info outline-info-soft size-[7px] shrink-0 animate-pulse rounded-full outline-2"
          />
          {/* The dot is colour alone, so the words are there for anyone who can't see it. */}
          <span className="sr-only">Building on the builder</span>
          {progress !== null && (
            <span data-build-phase={progress.phase} className="text-muted font-mono text-[11px]">
              {progress.phase} · {durationLabel(progress.phase_started_at, null, now)}
            </span>
          )}
        </span>
      )}
      {c.head !== null && <ChannelApplyButton channel={c.name} repo={repo} />}
    </span>
  );
}

/** Applies a channel's newest commit to every host that runs it and is behind (`applyChannel`):
 * a quiet ghost button, same idle/loading/disabled choreography as a per-host apply. */
function ChannelApplyButton({ channel, repo }: { channel: string; repo?: string }) {
  const { applyChannel } = useActions();
  const [sending, setSending] = useState(false);
  async function apply() {
    setSending(true);
    try {
      await applyChannel(channel, repo);
    } finally {
      setSending(false);
    }
  }
  return (
    <ActGate>
      {(gate) => (
        <Button
          variant="ghost"
          size="icon-sm"
          className="border-line size-6 border"
          disabled={sending || gate.disabled}
          title={gate.title ?? `Apply ${channel} newest to every host behind it`}
          aria-busy={sending}
          onClick={gate.disabled ? undefined : apply}
        >
          <Apply aria-hidden="true" className={sending ? "size-3.5 animate-spin" : "size-3.5"} />
          <span className="sr-only">Apply {channel} newest</span>
        </Button>
      )}
    </ActGate>
  );
}

const Arrow = () => (
  <span aria-hidden="true" className="text-faint text-[13px]">
    →
  </span>
);

const Separator = () => <span aria-hidden="true" className="bg-line h-3.5 w-px" />;
