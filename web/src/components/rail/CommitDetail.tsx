// The inspector's commit view: a live build (phase stepper, host chips, stuck warning, the log
// behind a disclosure) for the commit building right now, else each host's recorded result —
// reusing #26's build components exactly as the brief asks, not a new log viewer.
import { useState } from "preact/hooks";
import type { BuildView } from "@/bindings/BuildView";
import type { HostView } from "@/bindings/HostView";
import { CommitHash } from "@/components/fleet/CommitHash";
import { BuildLogPanel } from "@/components/builds/BuildLogPanel";
import { HostStateChips } from "@/components/builds/HostStateChips";
import { PhaseStepper } from "@/components/builds/PhaseStepper";
import { StuckWarning } from "@/components/builds/StuckWarning";
import { Button } from "@/components/ui/button";
import { useBuildProgress } from "@/connection/hooks";
import { Applied, Failed, Log } from "@/icons";
import { onlineLabel, shortRev } from "@/lib/format";
import { hostsAt, isBuildingFor } from "@/lib/rail";
import { goToFleet } from "@/lib/railRoute";
import { ago } from "@/lib/time";

export function CommitDetail({
  repo,
  channel,
  commit,
  build,
  historyNote,
  hosts,
  now,
}: {
  repo: string;
  channel: string;
  commit: string;
  build: BuildView | null;
  historyNote: string | null;
  hosts: HostView[];
  now: number;
}) {
  const pinned = hostsAt(hosts, commit);
  const building = build !== null && isBuildingFor(build, repo, channel);
  return (
    <div className="flex flex-col gap-4">
      <div>
        <h2 className="m-0 text-[15px] font-semibold">
          {build?.subject ?? (historyNote === null ? "Commit not in the mirror" : `Commit ${shortRev(commit)}`)}
        </h2>
        <div className="text-faint mt-1 flex flex-wrap items-center gap-2 text-[12px]">
          <CommitHash rev={commit} className="bg-transparent px-0 py-0 text-[12px]" />
          <span>·</span>
          <span>{repo === "default" ? channel : `${repo}/${channel}`}</span>
          {build?.finished_at != null && (
            <>
              <span>·</span>
              <span>{ago(build.finished_at, now)}</span>
            </>
          )}
        </div>
      </div>
      {build === null ? (
        <p className="text-muted text-[13px] break-words">{historyNote ?? "Commit not found in this channel's visible history."}</p>
      ) : building ? (
        <BuildProgressBlock commit={commit} now={now} />
      ) : (
        <HostResultsBlock build={build} />
      )}
      {pinned.length > 0 && (
        <div>
          <h2 className="text-muted mt-0 mb-2 text-[12px] font-semibold">Machines pinned here</h2>
          <ul className="border-line m-0 flex list-none flex-col gap-0 rounded-md border p-0">
            {pinned.map((h) => (
              <li key={h.name} className="border-line flex items-center justify-between gap-2 border-b px-3 py-2 text-[13px] last:border-b-0">
                <button
                  type="button"
                  className="text-fg hover:text-accent cursor-pointer font-medium"
                  onClick={() => goToFleet(repo, channel, { kind: "machine", name: h.name })}
                >
                  {h.name}
                </button>
                <span className="text-faint text-[11.5px]">{onlineLabel(h, now)}</span>
              </li>
            ))}
          </ul>
        </div>
      )}
    </div>
  );
}

function BuildProgressBlock({ commit, now }: { commit: string; now: number }) {
  const progress = useBuildProgress(commit);
  const [showLog, setShowLog] = useState(false);
  if (progress === null) return <p className="text-muted text-[12.5px]">Building — no live progress yet.</p>;
  return (
    <div className="border-line flex flex-col gap-2.5 rounded-md border p-3">
      <PhaseStepper progress={progress} now={now} />
      <HostStateChips hosts={progress.hosts} />
      <StuckWarning lastOutputAt={progress.last_output_at} now={now} />
      {progress.activity !== null && (
        <p className="text-muted m-0 min-w-0 truncate font-mono text-[11.5px]" title={progress.activity}>
          {progress.activity}
        </p>
      )}
      <Button variant="ghost" size="sm" className="self-start" onClick={() => setShowLog((v) => !v)}>
        <Log aria-hidden="true" />
        {showLog ? "Hide live log" : "Show live log"}
      </Button>
      {showLog && <BuildLogPanel commit={commit} />}
    </div>
  );
}

function HostResultsBlock({ build }: { build: BuildView }) {
  if (build.hosts.length === 0)
    return (
      <p className="text-muted text-[12.5px]">
        This commit was not built directly — superseded by the next one, or part of a merge.
      </p>
    );
  return (
    <ul className="border-line m-0 flex list-none flex-col gap-0 rounded-md border p-0">
      {build.hosts.map((h) => (
        <li key={h.name} className="border-line flex flex-col gap-1.5 border-b px-3 py-2 last:border-b-0">
          <div className="flex min-w-0 items-center gap-2 text-[12.5px]">
            {h.ok ? (
              <Applied aria-hidden="true" className="text-ok size-3.5 shrink-0" />
            ) : (
              <Failed aria-hidden="true" className="text-bad size-3.5 shrink-0" />
            )}
            <span className="font-medium">{h.name}</span>
            {h.path !== null && (
              <span className="text-muted min-w-0 truncate font-mono text-xs" title={h.path}>
                {h.path}
              </span>
            )}
          </div>
          {!h.ok && h.log !== null && (
            <details className="text-[12.5px]">
              <summary className="text-muted hover:text-fg cursor-pointer">Show log</summary>
              <pre className="bg-log-bg text-log-fg mt-1.5 mb-0 max-h-96 overflow-auto rounded-sm px-3 py-2.5 font-mono text-xs leading-relaxed break-all whitespace-pre-wrap">
                {h.log}
              </pre>
            </details>
          )}
        </li>
      ))}
    </ul>
  );
}
