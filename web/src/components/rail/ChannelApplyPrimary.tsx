// The one filled primary on the fleet screen (brief step 4): applies a channel's newest commit
// to every machine on it that is not up to date, after a confirmation that lists them. Rendered
// once in the inspector's header (desktop) and a second, small copy in the rail head that only
// shows below the two-pane breakpoint, where that header is hidden. Only one copy is ever
// visible at a given width.
import { useState } from "preact/hooks";
import type { HostView } from "@/bindings/HostView";
import { ActGate } from "@/components/fleet/ActGate";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog";
import { useActions, useActPermission, useFleet } from "@/connection/hooks";
import { Apply } from "@/icons";
import { cn } from "@/lib/cn";
import { behindLabel, count } from "@/lib/format";
import { headBuilding } from "@/lib/rail";

/** What the confirmation says beside a machine that will not switch right away. */
function note(h: HostView): string {
  if (h.online === "off") return "off: applied when it comes online";
  if (h.online === "agent_unreachable") return "agent not answering: applied when it does";
  return behindLabel(h.behind);
}

export function ChannelApplyPrimary({
  channel,
  repo,
  hosts,
  className,
}: {
  channel: string;
  /** Which repo's own route this posts to; unset for the old unscoped route. */
  repo?: string;
  /** The channel's own hosts. */
  hosts: HostView[];
  className?: string;
}) {
  const { applyChannel } = useActions();
  const { snapshot } = useFleet();
  const act = useActPermission();
  // What the open dialog lists and sends, captured when it opened.
  const [listed, setListed] = useState<HostView[] | null>(null);
  const [sending, setSending] = useState(false);
  // The server skips the same ones: 0 behind. An unknown distance is applied.
  const targets = hosts.filter((h) => h.behind !== 0).sort((a, b) => a.name.localeCompare(b.name));
  // The server answers only once the head is built (darwin machines are never built).
  const waits =
    targets.some((h) => h.os !== "darwin") && headBuilding(snapshot?.channels ?? [], repo ?? "default", channel);
  const named = repo === undefined ? channel : `${repo} / ${channel}`;

  async function confirm() {
    if (listed === null) return;
    // Closed at once: the request can wait for a build, and the button says so meanwhile.
    setListed(null);
    setSending(true);
    try {
      await applyChannel(
        channel,
        repo,
        listed.map((h) => h.name),
      );
    } finally {
      setSending(false);
    }
  }

  return (
    <Dialog
      open={listed !== null}
      onOpenChange={(open) => {
        // A disabled trigger cannot open it; this keeps any other way in shut too.
        if (open && (!act.visible || act.disabledReason !== null)) return;
        setListed(open ? targets : null);
      }}
    >
      <ActGate className={cn("inline-flex shrink-0", className)}>
        {(gate) => (
          <DialogTrigger asChild>
            <Button size="sm" disabled={sending || gate.disabled || targets.length === 0} title={gate.title}>
              <Apply aria-hidden="true" className={sending ? "animate-spin" : undefined} />
              {sending
                ? waits
                  ? "Waiting for build"
                  : "Applying"
                : targets.length === 0
                  ? "All up to date"
                  : `Apply newest · ${count(targets.length, "machine")}`}
            </Button>
          </DialogTrigger>
        )}
      </ActGate>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Apply newest to {named}?</DialogTitle>
          <DialogDescription>
            These machines switch to the newest commit on <span className="font-mono">{channel}</span>. Machines
            already up to date are left alone.
          </DialogDescription>
        </DialogHeader>
        <ul className="border-line bg-bg m-0 max-h-72 list-none overflow-y-auto rounded-sm border p-0">
          {listed?.map((h) => (
            <li
              key={h.name}
              data-target={h.name}
              className="border-line flex justify-between gap-3 border-b px-3 py-1.5 last:border-b-0"
            >
              <span className="font-medium">{h.name}</span>
              <span className="text-muted text-right text-xs">{note(h)}</span>
            </li>
          ))}
        </ul>
        <DialogFooter>
          <DialogClose asChild>
            <Button variant="outline">Cancel</Button>
          </DialogClose>
          <Button onClick={confirm}>Apply to {count(listed?.length ?? 0, "machine")}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
