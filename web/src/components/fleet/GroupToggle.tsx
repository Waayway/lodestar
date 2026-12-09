import { cn } from "@/lib/cn";
import { GROUP_MODES, type GroupMode } from "@/lib/format";
import type { GroupModeState } from "@/lib/groupMode";

const options: Record<GroupMode, { label: string; title: string }> = {
  status: { label: "Status", title: "Group the machines by status" },
  type: { label: "Type", title: "Group the machines by what the machine is" },
};

/**
 * What the machines table groups by, as two words in a pill like `ThemeToggle`: the active one
 * sits on a chip, the other is muted. Words, not glyphs, since no mark says "by status".
 */
export function GroupToggle({ mode, setMode, className }: GroupModeState & { className?: string }) {
  return (
    <div
      role="group"
      aria-label="Group machines by"
      className={cn("border-line bg-panel inline-flex items-center rounded-full border p-0.5", className)}
    >
      {GROUP_MODES.map((m) => {
        const { label, title } = options[m];
        const active = m === mode;
        return (
          <button
            key={m}
            type="button"
            aria-pressed={active}
            title={title}
            onClick={() => setMode(m)}
            className={cn(
              "font-sans tracking-label cursor-pointer rounded-full px-2 py-1 text-[10.5px] font-bold uppercase transition-colors",
              active ? "bg-chip text-fg" : "text-muted hover:text-fg",
            )}
          >
            {label}
          </button>
        );
      })}
    </div>
  );
}
