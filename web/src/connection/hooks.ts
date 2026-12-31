// How components read the dashboard's data and act on it. The only way in: no component
// calls `fetch` or opens a socket itself.
import { useContext, useEffect, useMemo, useRef, useState } from "preact/hooks";
import type { ActivationEvent } from "@/bindings/ActivationEvent";
import type { ApplyRecord } from "@/bindings/ApplyRecord";
import type { AuditEvent } from "@/bindings/AuditEvent";
import type { BuildLogChunk } from "@/bindings/BuildLogChunk";
import type { BuildProgressView } from "@/bindings/BuildProgressView";
import type { BuildsView } from "@/bindings/BuildsView";
import type { Me } from "@/bindings/Me";
import type { PublicService } from "@/bindings/PublicService";
import type { ServiceView } from "@/bindings/ServiceView";
import type { Snapshot } from "@/bindings/Snapshot";
import type { UpdatesView } from "@/bindings/UpdatesView";
import {
  type Actions,
  ActionsContext,
  type BuildStream,
  BuildStreamContext,
  type ConnectionState,
  StateContext,
} from "@/connection/ConnectionProvider";
import * as client from "@/connection/client";
import type { FeedStatus } from "@/connection/feed";
import { type FetchState, finishFetch, type HeldLog, requestFetch } from "@/lib/applyLog";
import { type HeldBuildLog, mergeBuildLogChunk } from "@/lib/buildLog";
import { actPermission, type ViewMode } from "@/lib/viewer";

function useBuildStream(): BuildStream {
  const s = useContext(BuildStreamContext);
  if (s === null) throw new Error("useBuildLog/useBuildProgress outside <ConnectionProvider>");
  return s;
}

function useConnection(): ConnectionState {
  const s = useContext(StateContext);
  if (s === null) throw new Error("useConnection outside <ConnectionProvider>");
  return s;
}

/** The whole fleet (null until the first snapshot) and the feed's status. */
export function useFleet(): { snapshot: Snapshot | null; feed: FeedStatus } {
  const { snapshot, feed } = useConnection();
  return { snapshot, feed };
}

export type ApplyLogView = {
  host: string;
  applyId: string;
  /** The host's last apply when it is this one, so its state stays live; else null. */
  record: ApplyRecord | null;
  log: HeldLog | null;
  error: string | null;
  /** The machine's last activation (when its system last switched), or null. */
  activation: ActivationEvent | null;
};

/**
 * The apply log open in the sheet, or null when none is. With `host` and `applyId`, only that
 * apply's log (null when another one is open).
 */
export function useApplyLog(host?: string, applyId?: string): ApplyLogView | null {
  const { snapshot, openLog } = useConnection();
  if (openLog === null) return null;
  if (host !== undefined && (openLog.host !== host || openLog.applyId !== applyId)) return null;
  const h = snapshot?.hosts.find((x) => x.name === openLog.host);
  const last = h?.last_apply ?? null;
  return {
    host: openLog.host,
    applyId: openLog.applyId,
    record: last?.apply_id === openLog.applyId ? last : null,
    log: openLog.log,
    error: openLog.error,
    activation: h?.last_activation ?? null,
  };
}

/** The newest audit events, newest first; null until loaded. */
export function useAudit(): AuditEvent[] | null {
  return useConnection().audit;
}

/**
 * The service links (null until the first snapshot), each with its host's current online state
 * from the fleet list, so a host update alone moves the cards. Links on a host outside the
 * fleet keep the state the server sent.
 */
export function useServices(): ServiceView[] | null {
  const { snapshot } = useConnection();
  return useMemo(() => {
    if (snapshot === null) return null;
    const online = new Map(snapshot.hosts.map((h) => [h.name, h.online]));
    return snapshot.services.map((s) => ({ ...s, host_online: online.get(s.host) ?? s.host_online }));
  }, [snapshot]);
}

export function useActions(): Actions {
  const a = useContext(ActionsContext);
  if (a === null) throw new Error("useActions outside <ConnectionProvider>");
  return a;
}

/** Who the server says the viewer is; null until the first answer. */
export function useViewer(): Me | null {
  return useConnection().viewer;
}

/** Which state to render: loading, anonymous, signed in, or refused. */
export function useViewMode(): ViewMode {
  return useConnection().mode;
}

/** When `/api/me` is asked again after it could not be reached; null while it answers. */
export function useMeRetryAt(): number | null {
  return useConnection().meRetryAt;
}

/** The public service list for anonymous visitors; null until the first answer. */
export function usePublicServices(): PublicService[] | null {
  return useConnection().publicServices;
}

/** Whether the last request for the public list failed. */
export function usePublicServicesFailed(): boolean {
  return useConnection().publicFailed ?? false;
}

/** Whether action buttons show, and why they are disabled. */
export function useActPermission(): { visible: boolean; disabledReason: string | null } {
  const { viewer } = useConnection();
  return useMemo(() => actPermission(viewer), [viewer]);
}

/** Tracked software and the updater's runs; null until loaded. */
export function useUpdates(): UpdatesView | null {
  return useConnection().updates;
}

/** How often the Builds page asks `/api/builds/recent` while it is open. */
export const BUILDS_POLL_MS = 10_000;

/**
 * The newest builds for the Builds page: asked when it opens, every 10 s, and again as soon
 * as a channel's build state changes in the feed (a build starts, ends or is retried). `error`
 * is the last failure while there is nothing to show.
 */
export function useRecentBuilds(): { view: BuildsView | null; error: string | null } {
  const { snapshot } = useConnection();
  const [view, setView] = useState<BuildsView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const buildsKey = (snapshot?.channels ?? [])
    .map(
      (c) =>
        `${c.repo ?? ""}:${c.name}:${c.build?.commit ?? ""}:${c.build?.state ?? ""}:${c.build?.failed_hosts.join(",") ?? ""}`,
    )
    .join(" ");
  useEffect(() => {
    let stopped = false;
    const load = async () => {
      try {
        const next = await client.getRecentBuilds();
        if (!stopped) {
          setView(next);
          setError(null);
        }
      } catch (e) {
        if (!stopped) setError((e as Error).message);
      }
    };
    void load();
    const timer = setInterval(() => void load(), BUILDS_POLL_MS);
    return () => {
      stopped = true;
      clearInterval(timer);
    };
  }, [buildsKey]);
  return { view, error };
}

/**
 * `commit`'s build log: fetched from offset 0 and kept current by the WebSocket; `null` while
 * `commit` is `null`. A gap, and anything after which pushes may have been missed, catches up
 * over REST from the last offset held, one request at a time, until the server has nothing
 * new. Several cards can each watch their own commit at once.
 */
export function useBuildLog(commit: string | null): { log: HeldBuildLog | null; error: string | null } {
  const { onBuildLog, onResync } = useBuildStream();
  const [log, setLog] = useState<HeldBuildLog | null>(null);
  const [error, setError] = useState<string | null>(null);
  const logRef = useRef<HeldBuildLog | null>(null);
  useEffect(() => {
    if (commit === null) return;
    logRef.current = null;
    setLog(null);
    setError(null);
    let stopped = false;
    const apply = (chunk: BuildLogChunk) => {
      const m = mergeBuildLogChunk(logRef.current ?? undefined, chunk);
      if (m.kind !== "appended") return m.kind;
      logRef.current = m.log;
      if (!stopped) setLog(m.log);
      return m.kind;
    };
    // A running build never answers `eof`: "nothing new" ends the catch-up too, and the
    // WebSocket carries the rest.
    const readToEnd = async () => {
      for (;;) {
        const offset = logRef.current?.bytes ?? 0;
        let chunk;
        try {
          chunk = await client.getBuildLogChunk(commit, offset);
        } catch (e) {
          if (!stopped) setError((e as Error).message);
          return;
        }
        if (stopped) return;
        apply(chunk);
        if (chunk.eof || chunk.next <= offset) return;
      }
    };
    let fetching: FetchState = { fetching: false, again: false };
    const catchUp = async () => {
      const request = requestFetch(fetching);
      fetching = request.next;
      if (!request.start) return;
      for (;;) {
        await readToEnd();
        const finished = finishFetch(fetching);
        fetching = finished.next;
        if (!finished.start || stopped) return;
      }
    };
    void catchUp();
    const unsubscribeLog = onBuildLog(commit, (chunk) => {
      if (apply(chunk) === "gap") void catchUp();
    });
    const unsubscribeResync = onResync(() => void catchUp());
    return () => {
      stopped = true;
      unsubscribeLog();
      unsubscribeResync();
    };
  }, [commit, onBuildLog, onResync]);
  return { log, error };
}

/** `commit`'s live phase/host progress, from the WebSocket (seeded from `/api/builds/recent`
 * so it has a value before the first push); `null` while `commit` is `null` or finished. */
export function useBuildProgress(commit: string | null): BuildProgressView | null {
  const { onBuildProgress } = useBuildStream();
  const [view, setView] = useState<BuildProgressView | null>(null);
  useEffect(() => {
    if (commit === null) {
      setView(null);
      return;
    }
    setView(null);
    let stopped = false;
    let pushed = false;
    client.getRecentBuilds().then(
      (builds) => {
        // A push that arrived meanwhile is newer than this answer.
        if (stopped || pushed) return;
        setView(builds.builds.find((build) => build.commit === commit)?.progress ?? null);
      },
      () => {},
    );
    const unsubscribe = onBuildProgress(commit, (next) => {
      pushed = true;
      if (!stopped) setView(next);
    });
    return () => {
      stopped = true;
      unsubscribe();
    };
  }, [commit, onBuildProgress]);
  return view;
}
