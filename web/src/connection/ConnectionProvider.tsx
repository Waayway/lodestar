// The dashboard's data: the snapshot kept current by the feed, the open apply log, the audit
// list, and the actions that change things on the server. Components read it through
// `connection/hooks`; nothing else calls `fetch` or opens a socket.
import { createContext, type ComponentChildren } from "preact";
import { useCallback, useEffect, useMemo, useReducer, useRef, useState } from "preact/hooks";
import { toast } from "sonner";
import type { AuditEvent } from "@/bindings/AuditEvent";
import type { BuildLogChunk } from "@/bindings/BuildLogChunk";
import type { BuildProgressView } from "@/bindings/BuildProgressView";
import type { ChannelView } from "@/bindings/ChannelView";
import type { HostView } from "@/bindings/HostView";
import type { LogChunk } from "@/bindings/LogChunk";
import type { Me } from "@/bindings/Me";
import type { PromoteChannels } from "@/bindings/PromoteChannels";
import type { PublicService } from "@/bindings/PublicService";
import type { ServiceView } from "@/bindings/ServiceView";
import type { Snapshot } from "@/bindings/Snapshot";
import type { UpdatesView } from "@/bindings/UpdatesView";
import type { WsMessage } from "@/bindings/WsMessage";
import * as client from "@/connection/client";
import { BACKOFF_START_MS, connectFeed, type FeedStatus, nextBackoff } from "@/connection/feed";
import {
  type FetchState,
  finishFetch,
  fromText,
  type HeldLog,
  type LogWatch,
  mergeChunk,
  requestFetch,
  watchLog,
} from "@/lib/applyLog";
import { agentStatusText, shortRev } from "@/lib/format";
import { PUBLIC_POLL_MS, type ViewMode, viewMode } from "@/lib/viewer";

type Action =
  | { type: "snapshot"; data: Snapshot }
  | { type: "host"; data: HostView }
  | { type: "channels"; data: ChannelView[] }
  /** What `channels_updated` does not carry, from a fresh snapshot; `gone` names the hosts it
   * no longer lists. */
  | { type: "refetched"; data: Snapshot; gone: string[] }
  | { type: "services"; data: ServiceView[] };

export function reduceSnapshot(s: Snapshot | null, a: Action): Snapshot | null {
  if (a.type === "snapshot") return a.data;
  if (s === null) return s;
  switch (a.type) {
    case "host": {
      const i = s.hosts.findIndex((h) => h.name === a.data.name);
      const hosts = i < 0 ? [...s.hosts, a.data] : s.hosts.map((h, j) => (j === i ? a.data : h));
      return { ...s, hosts };
    }
    case "channels":
      return { ...s, channels: a.data };
    case "refetched":
      return {
        ...s,
        repos: a.data.repos,
        promote_candidate: a.data.promote_candidate,
        hosts: s.hosts.filter((h) => !a.gone.includes(h.name)),
      };
    case "services":
      return { ...s, services: a.data };
  }
}

/** The apply whose log is open in the sheet, and what we hold of that log. */
export type OpenLog = LogWatch & FetchState & { log: HeldLog | null; error: string | null };

/** How many audit events the dashboard shows. */
export const AUDIT_LIMIT = 8;
/** Feed messages that may add audit rows are batched into one request this long after. */
const AUDIT_DEBOUNCE_MS = 1000;

export type Actions = {
  /** Sends "apply newest" to one host; toasts the outcome. */
  applyHost: (host: string) => Promise<void>;
  /** Sends "apply newest" to a channel's machines that are not up to date (to `hosts` only,
   * when given); toasts the outcome. */
  applyChannel: (channel: string, repo?: string, hosts?: string[]) => Promise<void>;
  /**
   * Promotes `commit` along `pair`. `repo` names the route when several repos exist (its own
   * card posts to its own repo's route); without it, the old unscoped route. True when it was
   * pushed (the dialog closes then).
   */
  promote: (commit: string, pair: PromoteChannels, repo?: string) => Promise<boolean>;
  /** Starts an updater run ("Check now") and refreshes the updates panel; toasts a failure. */
  runUpdates: () => Promise<void>;
  /** Retries the failed hosts of a commit's build on the builder; toasts the outcome. */
  retryBuild: (commit: string) => Promise<void>;
  /** Opens the apply log sheet on one apply and fetches its log. */
  showLog: (host: string, applyId: string) => void;
  closeLog: () => void;
  /** Fetches the open log again (one request at a time). */
  fetchLog: () => void;
  /** Goes to the login and comes back to this page. */
  login: () => void;
  /** Ends the session, then goes to the start page. */
  logout: () => Promise<void>;
};

export type ConnectionState = {
  snapshot: Snapshot | null;
  feed: FeedStatus;
  openLog: OpenLog | null;
  /** Newest first; null until the first answer. */
  audit: AuditEvent[] | null;
  /** Who the server says the viewer is; null until the first answer. */
  viewer: Me | null;
  mode: ViewMode;
  /**
   * When `/api/me` is asked again after it could not be reached (ms since epoch); null once it
   * answers. With mode `loading` this is the "Can't reach the server" screen.
   */
  meRetryAt: number | null;
  /** What an anonymous visitor sees; null until the first answer. */
  publicServices: PublicService[] | null;
  /** Whether the last request for them failed. */
  publicFailed?: boolean;
  /** Tracked software and the updater's runs; null until the first answer (or when it fails). */
  updates: UpdatesView | null;
};

/** How often `/api/updates` is asked while a run is in progress. */
export const UPDATES_POLL_MS = 5000;
/** And while none is known of, so scheduled runs and new releases show on an open page. */
export const UPDATES_IDLE_POLL_MS = 5 * 60_000;

/**
 * A commit's live build log/progress, as pushed over the WebSocket: `useBuildLog`/
 * `useBuildProgress` subscribe per commit (several build cards can watch different commits at
 * once, so this is a listener map keyed by commit, not a single open-log slot like `openLog`).
 */
export type BuildStream = {
  onBuildLog: (commit: string, onChunk: (chunk: BuildLogChunk) => void) => () => void;
  onBuildProgress: (commit: string, onView: (view: BuildProgressView) => void) => () => void;
  /** Called when pushes may have been missed, or a build's state changed. */
  onResync: (listener: () => void) => () => void;
};

export const StateContext = createContext<ConnectionState | null>(null);
export const ActionsContext = createContext<Actions | null>(null);
export const BuildStreamContext = createContext<BuildStream | null>(null);

function reportError(what: string, e: unknown) {
  toast.error(what, { description: (e as Error).message });
}

export function ConnectionProvider({ children }: { children: ComponentChildren }) {
  const [snap, dispatch] = useReducer(reduceSnapshot, null);
  const [feed, setFeed] = useState<FeedStatus>({ kind: "connecting" });
  const [audit, setAudit] = useState<AuditEvent[] | null>(null);
  // The open log lives in a ref so WebSocket chunks and the log request always merge onto the
  // latest copy; the state mirrors it for rendering.
  const [openLog, setOpenLogState] = useState<OpenLog | null>(null);
  const openLogRef = useRef<OpenLog | null>(null);
  const setOpenLog = useCallback((o: OpenLog | null) => {
    openLogRef.current = o;
    setOpenLogState(o);
  }, []);
  const snapRef = useRef<Snapshot | null>(null);
  snapRef.current = snap;
  const [viewer, setViewer] = useState<Me | null>(null);
  const [meForbidden, setMeForbidden] = useState(false);
  const [meRetryAt, setMeRetryAt] = useState<number | null>(null);
  const [publicServices, setPublicServices] = useState<PublicService[] | null>(null);
  const [publicFailed, setPublicFailed] = useState(false);
  const [updates, setUpdates] = useState<UpdatesView | null>(null);
  // Numbers the snapshot refetches, so an answer older than what is shown is dropped.
  const refetchSeq = useRef(0);
  const appliedSeq = useRef(0);
  const buildLogListeners = useRef(new Map<string, Set<(chunk: BuildLogChunk) => void>>());
  const buildProgressListeners = useRef(new Map<string, Set<(view: BuildProgressView) => void>>());
  const resyncListeners = useRef(new Set<() => void>());
  const buildStream = useMemo<BuildStream>(
    () => ({
      onBuildLog(commit, onChunk) {
        const listeners = buildLogListeners.current;
        const set = listeners.get(commit) ?? new Set();
        set.add(onChunk);
        listeners.set(commit, set);
        return () => {
          set.delete(onChunk);
          if (set.size === 0) listeners.delete(commit);
        };
      },
      onBuildProgress(commit, onView) {
        const listeners = buildProgressListeners.current;
        const set = listeners.get(commit) ?? new Set();
        set.add(onView);
        listeners.set(commit, set);
        return () => {
          set.delete(onView);
          if (set.size === 0) listeners.delete(commit);
        };
      },
      onResync(listener) {
        resyncListeners.current.add(listener);
        return () => {
          resyncListeners.current.delete(listener);
        };
      },
    }),
    [],
  );

  // Fetches the open apply's whole log, one request at a time: asking while one is in flight
  // only marks it to run once more when the current one finishes (see `requestFetch`).
  const fetchLog = useCallback(() => {
    const o = openLogRef.current;
    if (!o) return;
    const r = requestFetch(o);
    setOpenLog({ ...o, ...r.next });
    if (r.start) void runFetches(o.host, o.applyId);

    async function runFetches(host: string, applyId: string) {
      for (;;) {
        let result: Partial<OpenLog>;
        try {
          const fetched = fromText(await client.getApplyLog(host, applyId));
          const held = openLogRef.current?.log;
          // Chunks that arrived while the request was in flight may already be past it.
          result = { log: held && held.bytes > fetched.bytes ? held : fetched, error: null };
        } catch (e) {
          result = { error: (e as Error).message };
        }
        const cur = openLogRef.current;
        if (!cur || cur.applyId !== applyId) return;
        const f = finishFetch(cur);
        setOpenLog({ ...cur, ...result, ...f.next });
        if (!f.start) return;
      }
    }
  }, [setOpenLog]);

  const onChunk = useCallback(
    (c: LogChunk) => {
      const o = openLogRef.current;
      if (!o || o.applyId !== c.apply_id) return;
      const m = mergeChunk(o.log ?? undefined, c);
      if (m.kind === "appended") setOpenLog({ ...o, log: m.log });
      else if (m.kind === "gap") fetchLog();
    },
    [fetchLog, setOpenLog],
  );

  // The audit list: refreshed shortly after anything that can add a row (a snapshot, a host
  // or channel update), one request at a time, failures keep the last list.
  const auditTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const auditFetch = useRef<FetchState>({ fetching: false, again: false });
  const loadAudit = useCallback(() => {
    const r = requestFetch(auditFetch.current);
    auditFetch.current = r.next;
    if (!r.start) return;
    void (async () => {
      for (;;) {
        try {
          setAudit(await client.getAudit(AUDIT_LIMIT));
        } catch {
          // Keep what is shown; the next update tries again.
        }
        const f = finishFetch(auditFetch.current);
        auditFetch.current = f.next;
        if (!f.start) return;
      }
    })();
  }, []);
  const refreshAudit = useCallback(() => {
    if (auditTimer.current) clearTimeout(auditTimer.current);
    auditTimer.current = setTimeout(loadAudit, AUDIT_DEBOUNCE_MS);
  }, [loadAudit]);
  useEffect(
    () => () => {
      if (auditTimer.current) clearTimeout(auditTimer.current);
    },
    [],
  );

  // Who is looking: asked once on mount (a network error retries with the feed's backoff) and
  // again when the feed gives up (`waiting`) or an action answers 401, since the session may
  // have ended. A failed re-ask keeps what is known.
  const meSeq = useRef(0);
  const meTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const meBackoff = useRef(BACKOFF_START_MS);
  const loadMe = useCallback(() => {
    const seq = ++meSeq.current;
    if (meTimer.current) clearTimeout(meTimer.current);
    client.getMe().then(
      (m) => {
        if (seq !== meSeq.current) return;
        meBackoff.current = BACKOFF_START_MS;
        setMeRetryAt(null);
        setMeForbidden(false);
        setViewer(m);
      },
      (e: unknown) => {
        if (seq !== meSeq.current) return;
        if (e instanceof client.ApiError && e.status === 403) {
          setMeRetryAt(null);
          setMeForbidden(true);
          return;
        }
        const wait = meBackoff.current;
        meBackoff.current = nextBackoff(wait);
        setMeRetryAt(Date.now() + wait);
        meTimer.current = setTimeout(loadMe, wait);
      },
    );
  }, []);
  useEffect(() => {
    loadMe();
    return () => {
      meSeq.current++;
      if (meTimer.current) clearTimeout(meTimer.current);
    };
  }, [loadMe]);

  const mode = viewMode(viewer, meForbidden || feed.kind === "forbidden");
  const signedIn = mode === "signed_in";
  const anonymous = mode === "anonymous";

  useEffect(() => {
    if (feed.kind === "waiting") loadMe();
  }, [feed.kind, loadMe]);

  // Anonymous visitors get the public list by polling; there is no socket for them.
  useEffect(() => {
    if (!anonymous) return;
    let stopped = false;
    const load = () =>
      client.getPublicServices().then(
        (l) => {
          if (stopped) return;
          setPublicServices(l);
          setPublicFailed(false);
        },
        (e: unknown) => {
          if (!stopped) setPublicFailed(true);
          // A session may have started elsewhere; otherwise keep the last list.
          if (!stopped && e instanceof client.ApiError && e.status === 401) loadMe();
        },
      );
    void load();
    const timer = setInterval(load, PUBLIC_POLL_MS);
    return () => {
      stopped = true;
      clearInterval(timer);
    };
  }, [anonymous, loadMe]);

  // The updates panel: `/api/updates` is not in the feed, so it is asked on load, after
  // "Check now", every few seconds while a run is going and every few minutes otherwise. A
  // failure keeps what is shown.
  const loadUpdates = useCallback(async () => {
    try {
      setUpdates(await client.getUpdates());
    } catch {
      // Keep the last answer; the next poll or click tries again.
    }
  }, []);
  useEffect(() => {
    if (signedIn) void loadUpdates();
  }, [signedIn, loadUpdates]);
  const updatesRunning = updates?.running === true;
  useEffect(() => {
    if (!signedIn) return;
    const timer = setInterval(() => void loadUpdates(), updatesRunning ? UPDATES_POLL_MS : UPDATES_IDLE_POLL_MS);
    return () => clearInterval(timer);
  }, [signedIn, updatesRunning, loadUpdates]);

  useEffect(
    () => {
      if (!signedIn) return;
      return connectFeed({
        onStatus: setFeed,
        isForbidden: client.isForbidden,
        onMessage: (m: WsMessage) => {
          const o = openLogRef.current;
          if (o) {
            const w = watchLog(o, m);
            if (w.running !== o.running) setOpenLog({ ...o, running: w.running });
            if (w.refetch) fetchLog();
          }
          if (m.type === "snapshot" || m.type === "channels_updated") {
            for (const listener of resyncListeners.current) listener();
          }
          switch (m.type) {
            case "host_updated":
              dispatch({ type: "host", data: m.data });
              refreshAudit();
              break;
            case "snapshot":
              appliedSeq.current = ++refetchSeq.current; // pending answers are older than this
              dispatch({ type: "snapshot", data: m.data });
              loadAudit();
              break;
            case "channels_updated": {
              dispatch({ type: "channels", data: m.data });
              refreshAudit();
              // Repo state, the promote candidate and removed hosts aren't in this message, and
              // can change while every head stays put (an eval failing or recovering, a promote
              // to a channel without machines), so ask each time.
              const seq = ++refetchSeq.current;
              const before = snapRef.current?.hosts.map((h) => h.name) ?? [];
              client.getSnapshot().then(
                (next) => {
                  if (seq < appliedSeq.current) return;
                  appliedSeq.current = seq;
                  const listed = new Set(next.hosts.map((h) => h.name));
                  dispatch({ type: "refetched", data: next, gone: before.filter((name) => !listed.has(name)) });
                },
                () => {},
              );
              break;
            }
            case "services_updated":
              dispatch({ type: "services", data: m.data });
              break;
            case "apply_log":
              onChunk(m.data);
              break;
            case "build_log":
              for (const listener of buildLogListeners.current.get(m.data.commit) ?? []) listener(m.data);
              break;
            case "build_progress":
              for (const listener of buildProgressListeners.current.get(m.data.commit) ?? []) listener(m.data);
              break;
          }
        },
      });
    },
    [signedIn, onChunk, fetchLog, setOpenLog, loadAudit, refreshAudit],
  );

  // An action that answers 401 means the session is gone: re-ask who we are, then report.
  const fail = useCallback(
    (what: string, e: unknown) => {
      if (e instanceof client.ApiError && e.status === 401) loadMe();
      reportError(what, e);
    },
    [loadMe],
  );

  const actions = useMemo<Actions>(
    () => ({
      async applyHost(host) {
        try {
          const r = await client.applyHost(host);
          const note = agentStatusText(host, r.agent_status);
          if (note) toast.warning(note);
          else toast.success(`Apply started on ${host}`);
        } catch (e) {
          fail(`Apply on ${host} failed`, e);
        }
      },
      async applyChannel(channel, repo, hosts) {
        try {
          const r = await client.applyChannel(channel, repo, hosts);
          const notes = Object.entries(r.agent_status)
            .map(([host, s]) => agentStatusText(host, s))
            .filter((n): n is string => n !== null);
          const started = Object.values(r.agent_status).filter((s) => s === "202").length;
          const total = Object.keys(r.apply_ids).length;
          const summary = `Apply started on ${started} of ${total} ${total === 1 ? "machine" : "machines"} on ${channel}`;
          if (total === 0) toast.success(`Nothing to apply: ${channel} is up to date`);
          else if (notes.length > 0)
            toast.warning(summary, {
              description: (
                <ul className="flex flex-col gap-1">
                  {notes.map((n) => (
                    <li key={n}>{n}</li>
                  ))}
                </ul>
              ),
            });
          else toast.success(summary);
        } catch (e) {
          fail(`Apply to ${channel} failed`, e);
        }
      },
      async promote(commit, pair, repo) {
        try {
          await client.promote(commit, repo);
          toast.success(`${pair.to} moved to ${shortRev(commit)}`);
          return true;
        } catch (e) {
          fail("Promote failed", e);
          return false;
        }
      },
      async runUpdates() {
        try {
          await client.runUpdates();
        } catch (e) {
          // 409: a run is already going; the refresh below shows it.
          if (!(e instanceof client.ApiError && e.status === 409)) fail("Update check failed", e);
        }
        await loadUpdates();
      },
      async retryBuild(commit) {
        try {
          const r = await client.retryBuild(commit);
          toast.success(
            r.retried.length > 0 ? `Retrying the build on ${r.retried.join(", ")}` : "No failed build to retry",
          );
        } catch (e) {
          fail("Retry build failed", e);
        }
      },
      showLog(host, applyId) {
        const rec = snapRef.current?.hosts.find((h) => h.name === host)?.last_apply;
        const running = rec?.apply_id === applyId ? rec.state === "running" : null;
        setOpenLog({ host, applyId, running, log: null, error: null, fetching: false, again: false });
        fetchLog();
      },
      closeLog() {
        setOpenLog(null);
      },
      fetchLog,
      login() {
        location.assign(client.loginUrl(location.pathname + location.hash));
      },
      async logout() {
        try {
          await client.logout();
        } catch (e) {
          reportError("Logout failed", e);
          return;
        }
        location.assign("/");
      },
    }),
    [fetchLog, setOpenLog, fail, loadUpdates],
  );

  const state = useMemo<ConnectionState>(
    () => ({ snapshot: snap, feed, openLog, audit, viewer, mode, meRetryAt, publicServices, publicFailed, updates }),
    [snap, feed, openLog, audit, viewer, mode, meRetryAt, publicServices, publicFailed, updates],
  );

  return (
    <ActionsContext.Provider value={actions}>
      <BuildStreamContext.Provider value={buildStream}>
        <StateContext.Provider value={state}>{children}</StateContext.Provider>
      </BuildStreamContext.Provider>
    </ActionsContext.Provider>
  );
}
