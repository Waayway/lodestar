// The one filled primary on the fleet screen (brief step 4): applies a channel's newest commit
// to every host behind it. Rendered once in the inspector's header (desktop) and a second,
// small copy in the rail head that only shows below the two-pane breakpoint — the inspector
// does not mount until something is selected on a narrow screen, so without this copy the
// button would be unreachable there. Only one copy is ever visible at a given width.
import { useState } from "preact/hooks";
import type { HostView } from "@/bindings/HostView";
import { ActGate } from "@/components/fleet/ActGate";
import { Button } from "@/components/ui/button";
import { useActions } from "@/connection/hooks";
import { Apply } from "@/icons";
import { cn } from "@/lib/cn";

export function ChannelApplyPrimary({
  channel,
  repo,
  hosts,
  className,
}: {
  channel: string;
  /** Which repo's own route this posts to; unset for the old unscoped route. */
  repo?: string;
  /** The channel's own hosts, to suffix the live "N behind" count. */
  hosts: HostView[];
  className?: string;
}) {
  const { applyChannel } = useActions();
  const [sending, setSending] = useState(false);
  const behind = hosts.filter((h) => (h.behind ?? 0) > 0).length;
  async function apply() {
    setSending(true);
    try {
      await applyChannel(channel, repo);
    } finally {
      setSending(false);
    }
  }
  return (
    <ActGate className={cn("inline-flex shrink-0", className)}>
      {(gate) => (
        <Button
          size="sm"
          disabled={sending || gate.disabled}
          title={gate.title}
          onClick={gate.disabled ? undefined : apply}
        >
          <Apply aria-hidden="true" className={sending ? "animate-spin" : undefined} />
          {sending ? "Applying" : `Apply newest${behind > 0 ? ` · ${behind} behind` : ""}`}
        </Button>
      )}
    </ActGate>
  );
}
