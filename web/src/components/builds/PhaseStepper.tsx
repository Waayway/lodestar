import type { BuildProgressView } from "@/bindings/BuildProgressView";
import { buildPhaseStepStyle, toneText } from "@/lib/tones";
import { cn } from "@/lib/cn";
import { durationLabel } from "@/lib/time";

/** The phases a build goes through, in order; the server may send one this list does not know
 * (a newer build), which is drawn as if it were still ahead. */
const PHASES = ["evaluate", "copy", "build", "verify", "publish", "index"] as const;

const PHASE_LABEL: Record<(typeof PHASES)[number], string> = {
  evaluate: "Evaluate",
  copy: "Copy",
  build: "Build",
  verify: "Verify",
  publish: "Publish",
  index: "Index",
};

/** Where a build is right now, as a row of phases: done ones checked, the current one spinning
 * with how long it has been in it, the rest queued. */
export function PhaseStepper({ progress, now }: { progress: BuildProgressView; now: number }) {
  const currentIndex = PHASES.indexOf(progress.phase as (typeof PHASES)[number]);
  return (
    <ol data-phase-stepper className="m-0 flex flex-wrap items-center gap-x-1 gap-y-1.5 p-0 text-[11.5px]">
      {PHASES.map((phase, i) => {
        const state = currentIndex < 0 ? "upcoming" : i < currentIndex ? "done" : i === currentIndex ? "current" : "upcoming";
        const { tone, icon: Icon, spin } = buildPhaseStepStyle[state];
        return (
          <li key={phase} data-phase={phase} data-phase-state={state} className="flex items-center gap-1">
            {i > 0 && (
              <span aria-hidden="true" className="text-faint mx-0.5">
                →
              </span>
            )}
            <span className={cn("inline-flex items-center gap-1 font-medium", toneText[tone], state === "current" && "font-semibold")}>
              <Icon aria-hidden="true" className={spin ? "size-3.5 animate-spin" : "size-3.5"} />
              {PHASE_LABEL[phase] ?? phase}
              {state === "current" && (
                <span className="text-muted font-mono font-normal">{durationLabel(progress.phase_started_at, null, now)}</span>
              )}
            </span>
          </li>
        );
      })}
    </ol>
  );
}
