// What is wrong with a repo's host list: which list the page shows instead, and the full Nix
// error behind a disclosure.
import type { RepoView } from "@/bindings/RepoView";
import { Attention } from "@/icons";
import { repoState } from "@/lib/rail";

export function RepoAlert({ repo, named }: { repo: RepoView; named: boolean }) {
  const state = repoState(repo.state);
  if (state === null) return null;
  return (
    <div role="alert" data-repo-alert={repo.name} className="bg-warn-soft text-warn min-w-0 rounded-md px-3 py-2 text-[12.5px]">
      <p className="m-0 flex items-start gap-2 font-medium">
        <Attention aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
        <span className="min-w-0">
          {named && `${repo.name}: `}
          {state.summary}.{" "}
          {state.summary === "no host list"
            ? "The machine list has never been evaluated, so there are no machines to show."
            : "The machines shown are from the last good evaluation."}
        </span>
      </p>
      {state.detail !== null && (
        <details className="mt-1">
          <summary className="cursor-pointer">Show the error</summary>
          <pre className="text-fg mt-1.5 mb-0 max-h-96 overflow-auto font-mono text-xs leading-relaxed break-all whitespace-pre-wrap">
            {state.detail}
          </pre>
        </details>
      )}
    </div>
  );
}
