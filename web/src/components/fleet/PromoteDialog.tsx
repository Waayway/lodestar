import { useState } from "preact/hooks";
import type { ChannelView } from "@/bindings/ChannelView";
import type { PromoteChannels } from "@/bindings/PromoteChannels";
import { ActGate } from "@/components/fleet/ActGate";
import { CommitHash } from "@/components/fleet/CommitHash";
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
import { useActions, useActPermission } from "@/connection/hooks";
import { Promote } from "@/icons";
import { shortRev } from "@/lib/format";

/**
 * "Promote from → to": the button in the channel strip, and the confirmation that
 * fast-forwards `to` to the candidate. The commit is fixed when the dialog opens, so a commit
 * landing on `from` meanwhile can't change what the confirmation promotes.
 */
export function PromoteDialog({
  candidate,
  pair,
  channels,
  repo,
  blocked,
}: {
  /** The commit on `pair.from` that `pair.to` can fast-forward to. */
  candidate: string;
  pair: PromoteChannels;
  channels: ChannelView[];
  /** Which repo's own route this posts to; unset for the old unscoped route. */
  repo?: string;
  /** Why the candidate cannot be promoted yet; the server refuses it then too. */
  blocked?: string;
}) {
  const { promote } = useActions();
  const act = useActPermission();
  // What the open dialog promotes, captured when it opened.
  const [target, setTarget] = useState<{ commit: string; subject: string | null } | null>(null);
  const [sending, setSending] = useState(false);
  const subjectOf = (commit: string) => channels.find((c) => c.head === commit)?.head_subject ?? null;
  const shown = target?.commit ?? candidate;
  const subject = target ? target.subject : subjectOf(candidate);
  const targetHead = channels.find((c) => c.name === pair.to)?.head ?? null;

  async function confirm() {
    if (target === null) return;
    setSending(true);
    try {
      if (await promote(target.commit, pair, repo)) setTarget(null);
    } finally {
      setSending(false);
    }
  }

  return (
    <Dialog
      open={target !== null}
      onOpenChange={(o) => {
        if (sending) return;
        // A disabled trigger cannot open it; this keeps any other way in shut too.
        if (o && (!act.visible || act.disabledReason !== null || blocked !== undefined)) return;
        setTarget(o ? { commit: candidate, subject: subjectOf(candidate) } : null);
      }}
    >
      <ActGate>
        {(gate) => (
          <DialogTrigger asChild>
            <Button size="sm" disabled={gate.disabled || blocked !== undefined} title={gate.title}>
              <Promote aria-hidden="true" />
              Promote {shortRev(candidate)}
            </Button>
          </DialogTrigger>
        )}
      </ActGate>
      {blocked !== undefined && act.visible && (
        <p data-promote-blocked className="text-muted mt-1.5 mb-0 text-xs break-words">
          Promote waits for a good build: {blocked}.
        </p>
      )}
      <DialogContent>
        <DialogHeader>
          <DialogTitle>
            Promote {pair.from} → {pair.to}?
          </DialogTitle>
          <DialogDescription>
            Fast-forwards <span className="font-mono">{pair.to}</span> to this commit and pushes
            it. Machines on {pair.to} change only when you apply.
          </DialogDescription>
        </DialogHeader>
        <div className="border-line bg-bg rounded-sm border p-3">
          <div className="flex items-baseline gap-2">
            <CommitHash rev={shown} className="font-semibold" />
            <span className="min-w-0 break-words">{subject ?? "(subject unavailable)"}</span>
          </div>
          {targetHead && (
            <div className="text-muted mt-1 text-xs">
              {pair.to} is now at <span className="font-mono">{shortRev(targetHead)}</span>
            </div>
          )}
        </div>
        <DialogFooter>
          <DialogClose asChild>
            <Button variant="outline" disabled={sending}>
              Cancel
            </Button>
          </DialogClose>
          <Button onClick={confirm} disabled={sending}>
            {sending ? "Promoting" : `Promote ${shortRev(shown)}`}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
