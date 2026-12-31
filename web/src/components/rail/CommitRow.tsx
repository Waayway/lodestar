// One row of the rail's commit history: a build-state glyph, the short hash, the subject, the
// machines pinned under it (never decorated, just their kind icons and name), and its age.
// Shared by the rail's own list and a machine's "newer builds" list (DIRECTION.md: "the
// machine detail... reusing the commit-row component").
import type { BuildView } from "@/bindings/BuildView";
import type { HostView } from "@/bindings/HostView";
import { MachineKindIcons } from "@/components/fleet/HostParts";
import { Applied, Building, Failed, Idle, type Icon } from "@/icons";
import { type BuildKind, hostProblem } from "@/lib/rail";
import { cn } from "@/lib/cn";
import { shortRev } from "@/lib/format";
import { ago } from "@/lib/time";

const GLYPH: Record<BuildKind, { icon: Icon; className: string; spin?: boolean }> = {
  building: { icon: Building, className: "text-info", spin: true },
  ok: { icon: Applied, className: "text-ok" },
  failed: { icon: Failed, className: "text-bad" },
  cached: { icon: Idle, className: "text-faint" },
};

function pinClass(h: HostView): string {
  const tone = hostProblem(h)?.tone;
  return tone === "bad" ? "text-bad font-semibold" : tone === "warn" ? "text-warn" : "text-faint";
}

export function CommitRow({
  build,
  kind,
  pinned,
  selected,
  now,
  onSelect,
  className,
}: {
  build: BuildView;
  kind: BuildKind;
  pinned: HostView[];
  selected: boolean;
  now: number;
  onSelect: () => void;
  className?: string;
}) {
  const { icon: Icon, className: glyphClass, spin } = GLYPH[kind];
  const failedHosts = build.hosts.filter((h) => !h.ok);
  return (
    <button
      type="button"
      data-commit={build.commit}
      data-build={kind}
      aria-current={selected || undefined}
      onClick={onSelect}
      className={cn(
        "border-line hover:bg-panel-2 flex w-full min-w-0 items-start gap-2.5 border-b px-3 py-2 text-left last:border-b-0",
        selected && "bg-accent-soft",
        className,
      )}
    >
      <Icon aria-hidden="true" className={cn("mt-0.5 size-3.5 shrink-0", glyphClass, spin && "animate-spin")} />
      <span className="text-faint shrink-0 font-mono text-[12px]">{shortRev(build.commit)}</span>
      <span className="min-w-0 flex-1">
        <span className="block truncate text-[13px]" title={build.subject ?? undefined}>
          {build.subject ?? "Commit not in the mirror"}
        </span>
        {pinned.length > 0 && (
          <span className="mt-1 flex flex-wrap gap-x-2.5 gap-y-0.5">
            {pinned.map((h) => (
              <span
                key={h.name}
                className={cn("inline-flex items-center gap-1 text-[11px]", pinClass(h))}
              >
                <MachineKindIcons host={h} />
                {h.name}
              </span>
            ))}
          </span>
        )}
        {kind === "failed" && (
          <span className="text-bad mt-1 block text-[11px]">
            {failedHosts.length} host{failedHosts.length === 1 ? "" : "s"} failed
          </span>
        )}
      </span>
      <span className="text-faint shrink-0 text-[11px] whitespace-nowrap">
        {build.finished_at !== null ? ago(build.finished_at, now) : kind === "building" ? "building" : "—"}
      </span>
    </button>
  );
}
