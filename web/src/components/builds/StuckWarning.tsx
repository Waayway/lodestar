import { Attention } from "@/icons";

/** A build with no output this long may be stuck, not just slow. */
export const STUCK_AFTER_SECS = 120;

/** "No output for Xm": shown once the newest build output line is old enough that the build
 * might be stuck, not merely in a quiet phase (a long `nix copy`, say). */
export function StuckWarning({ lastOutputAt, now }: { lastOutputAt: number; now: number }) {
  const idleFor = now - lastOutputAt;
  if (idleFor < STUCK_AFTER_SECS) return null;
  return (
    <p data-stuck-warning className="text-warn m-0 flex items-center gap-1.5 text-[12px] font-medium">
      <Attention aria-hidden="true" className="size-3.5" />
      No output for {Math.floor(idleFor / 60)}m — the build may be stuck.
    </p>
  );
}
