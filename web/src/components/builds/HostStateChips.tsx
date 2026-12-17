import type { HostProgressView } from "@/bindings/HostProgressView";
import { Badge } from "@/components/ui/badge";
import { hostProgressStateStyle } from "@/lib/tones";

/** Every host's place in the current phase, as a row of small chips: colour, icon and the
 * state word, so a host stuck on `copying` while the rest moved to `building` stands out. */
export function HostStateChips({ hosts }: { hosts: HostProgressView[] }) {
  if (hosts.length === 0) return null;
  return (
    <ul data-host-chips className="m-0 flex list-none flex-wrap gap-1.5 p-0">
      {hosts.map((host) => {
        const { tone, icon: Icon, spin } = hostProgressStateStyle(host.state);
        return (
          <li key={host.name}>
            <Badge tone={tone} data-host-chip={host.name} data-host-chip-state={host.state} className="text-[11px]">
              <Icon aria-hidden="true" className={spin ? "animate-spin" : undefined} />
              <span className="font-mono">{host.name}</span>
              <span className="text-faint">{host.state}</span>
            </Badge>
          </li>
        );
      })}
    </ul>
  );
}
