// The inspector's machine view: status, what it runs, the builds newer than that (the rail's
// own commit-row component, reused per DIRECTION.md), last apply and tracked versions,
// and the one primary action — all from parts `fleet/HostParts` already builds and tests.
import type { ComponentChildren } from "preact";
import type { BuildView } from "@/bindings/BuildView";
import type { HostView } from "@/bindings/HostView";
import { BehindCount } from "@/components/fleet/BehindCount";
import {
  ActivationLine,
  HostActions,
  LastApplyInfo,
  MachineKindIcons,
  RunningInfo,
} from "@/components/fleet/HostParts";
import { OnlineState } from "@/components/fleet/OnlineState";
import { VersionsCell } from "@/components/fleet/VersionsCell";
import { CommitRow } from "@/components/rail/CommitRow";
import { useUpdates } from "@/connection/hooks";
import { count, locationLabel, osLabel, roleLabel } from "@/lib/format";
import { buildKind, newerBuilds } from "@/lib/rail";
import { goToFleet } from "@/lib/railRoute";
import { cn } from "@/lib/cn";
import { ago } from "@/lib/time";

export function MachineDetail({
  repo,
  channel,
  host,
  builds,
  now,
}: {
  repo: string;
  channel: string;
  host: HostView | null;
  /** This repo's recent build history, newest first. */
  builds: BuildView[];
  now: number;
}) {
  const software = useUpdates()?.software ?? [];
  if (host === null) return <p className="text-muted text-[13px]">Machine not found.</p>;
  const newer = newerBuilds(builds, repo, host);
  return (
    <div className="flex flex-col gap-4">
      <div>
        <h1 className="m-0 flex items-center gap-2 text-[15px] font-semibold">
          <MachineKindIcons host={host} />
          {host.name}
        </h1>
        <div className="text-muted mt-1 text-[12.5px]">
          {[roleLabel(host.role) ?? "server", osLabel(host.os), locationLabel(host.location).text, `${repo}/${channel}`]
            .filter(Boolean)
            .join(" · ")}
        </div>
      </div>
      {host.last_apply?.state === "failed" && (
        <div className="bg-bad-soft text-bad rounded-md px-3 py-2 text-[12.5px] break-words">
          Last apply failed: {host.last_apply.message ?? "no message"}
        </div>
      )}
      {host.online === "off" && (
        // A workstation someone turned off is not a fault (see `hostProblem`).
        <div
          className={cn(
            "rounded-md px-3 py-2 text-[12.5px]",
            host.role === "workstation" ? "bg-chip text-muted" : "bg-bad-soft text-bad",
          )}
        >
          Offline since {host.last_seen !== null ? ago(host.last_seen, now) : "unknown"}
        </div>
      )}
      <dl className="m-0 grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-2.5 text-[13px]">
        <Field label="Runs">
          <RunningInfo host={host} />
        </Field>
        <Field label="Behind">
          <BehindCount behind={host.behind} />
        </Field>
        <Field label="Online">
          <OnlineState host={host} now={now} />
        </Field>
        <Field label="Last apply">
          <LastApplyInfo host={host} now={now} />
        </Field>
        <Field label="Last activation">
          <ActivationLine host={host} now={now} />
        </Field>
      </dl>
      {newer.builds.length > 0 && (
        <div>
          <h2 className="text-muted mt-0 mb-2 text-[12px] font-semibold">
            {count(newer.builds.length, "newer build")}
            {!newer.reachesRunning && ` shown, ${count(host.behind!, "commit")} behind`}
          </h2>
          <div className="border-line rounded-md border">
            {newer.builds.map((b) => (
              <CommitRow
                key={b.commit}
                build={b}
                kind={buildKind(b, repo, channel)}
                pinned={[]}
                selected={false}
                now={now}
                onSelect={() => goToFleet(repo, channel, { kind: "commit", commit: b.commit })}
              />
            ))}
          </div>
        </div>
      )}
      {Object.keys(host.versions).length > 0 && (
        <div>
          <h2 className="text-muted mt-0 mb-2 text-[12px] font-semibold">Versions</h2>
          <VersionsCell versions={host.versions} software={software} />
        </div>
      )}
      <HostActions host={host} primary />
    </div>
  );
}

function Field({ label, children }: { label: string; children: ComponentChildren }) {
  return (
    <>
      <dt className="text-faint font-sans tracking-label pt-0.5 text-[10.5px] font-bold uppercase">{label}</dt>
      <dd className="m-0 min-w-0">{children}</dd>
    </>
  );
}
