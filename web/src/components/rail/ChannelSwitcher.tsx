// The repo+channel switch at the top of the rail (DIRECTION.md's `.channel-switch`): a tab per
// channel the repo has. Hidden entirely when there is only one, so a single-channel repo draws
// no empty control.
import type { ChannelView } from "@/bindings/ChannelView";
import { goToFleet } from "@/lib/railRoute";
import { cn } from "@/lib/cn";

export function ChannelSwitcher({
  channels,
  active,
  repo,
}: {
  channels: ChannelView[];
  active: string;
  repo: string;
}) {
  if (channels.length <= 1) return null;
  return (
    <div role="tablist" aria-label="Channel" className="border-line flex gap-1.5 overflow-x-auto border-b p-2">
      {channels.map((c) => (
        <button
          key={c.name}
          type="button"
          role="tab"
          aria-selected={c.name === active}
          data-channel={c.name}
          onClick={() => goToFleet(repo, c.name)}
          className={cn(
            "shrink-0 rounded-full border px-2.5 py-1 font-mono text-[11.5px] whitespace-nowrap",
            c.name === active ? "border-accent text-accent bg-accent-soft font-semibold" : "border-line text-muted hover:text-fg",
          )}
        >
          {c.name}
        </button>
      ))}
    </div>
  );
}
