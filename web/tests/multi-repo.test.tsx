// @vitest-environment jsdom
// Several repos on the rail (design 6.4, ported to the Rail fleet view): a repo tab switches
// which repo's rail+inspector is shown (one at a time — the commit history is repo-scoped),
// keyed and routed by (repo, name) so same-named channels in different repos never collide.
import { act, cleanup, fireEvent, render, screen } from "@testing-library/preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ChannelView } from "@/bindings/ChannelView";
import type { RepoView } from "@/bindings/RepoView";
import type { Snapshot } from "@/bindings/Snapshot";
import { ChannelStrip } from "@/components/fleet/ChannelStrip";
import { ConnectionProvider } from "@/connection/ConnectionProvider";
import { DashboardPage } from "@/pages/DashboardPage";
import { shortRev } from "@/lib/format";
import { fakeActions, host, me, NOW, withActions } from "./helpers";

afterEach(() => {
  cleanup();
  location.hash = "";
});

const channel = (repo: string, name: string, head: string): ChannelView => ({
  name,
  repo,
  head,
  head_subject: `${repo}/${name} commit`,
  build: null,
});

const repoView = (over: Partial<RepoView>): RepoView => ({
  name: "servers",
  hosts: 1,
  state: "ok",
  heads: {},
  promote: { from: "unstable", to: "stable" },
  promote_candidate: null,
  ...over,
});

function twoRepoSnap(): Snapshot {
  return {
    hosts: [
      host({ name: "atlas", repo: "servers", channel: "stable" }),
      host({ name: "laptop", repo: "workstations", channel: "stable" }),
    ],
    channels: [
      channel("servers", "unstable", "a".repeat(40)),
      channel("servers", "stable", "b".repeat(40)),
      channel("workstations", "unstable", "c".repeat(40)),
      channel("workstations", "stable", "d".repeat(40)),
    ],
    repos: [
      repoView({ name: "servers", promote_candidate: "a".repeat(40) }),
      repoView({ name: "workstations", promote: null, promote_candidate: null }),
    ],
    promote_candidate: null,
    promote: null,
    viewer: "alice@example.com",
    demo: false,
    services: [],
  };
}

function show(snap: Snapshot) {
  return render(withActions(fakeActions(), <DashboardPage />, { snapshot: snap }));
}

function repoTab(container: Element, repoName: string): HTMLElement {
  const tab = container.querySelector(`[role="tab"][data-repo="${repoName}"]`);
  if (tab === null) throw new Error(`no repo tab for ${repoName}`);
  return tab as HTMLElement;
}

/** Clicks a tab (which navigates by setting `location.hash`) and lets the `hashchange`
 * listener's state update flush before the next assertion. */
async function clickTab(el: HTMLElement) {
  fireEvent.click(el);
  await act(async () => {
    await new Promise((r) => setTimeout(r));
  });
}

describe("several repos on the dashboard", () => {
  it("defaults to the first repo's own default channel, with only its own hosts", () => {
    const { container } = show(twoRepoSnap());
    expect(repoTab(container, "servers").getAttribute("aria-selected")).toBe("true");
    expect(repoTab(container, "workstations").getAttribute("aria-selected")).toBe("false");
    expect(container.textContent).toContain("atlas");
    expect(container.textContent).not.toContain("laptop");
  });

  it("switches which repo's rail+inspector shows on a repo tab click, never both at once", async () => {
    const { container } = show(twoRepoSnap());
    await clickTab(repoTab(container, "workstations"));
    expect(repoTab(container, "workstations").getAttribute("aria-selected")).toBe("true");
    expect(container.textContent).toContain("laptop");
    expect(container.textContent).not.toContain("atlas");
  });

  it("turns a repo's tab state amber when it is not ok", () => {
    const snap = twoRepoSnap();
    snap.repos = [
      repoView({ name: "servers", state: "ok" }),
      repoView({ name: "workstations", state: "eval failed: timed out", promote: null, promote_candidate: null }),
    ];
    const { container } = show(snap);
    expect(repoTab(container, "servers").querySelector("[data-repo-state]")).toBeNull();
    const workstationsState = repoTab(container, "workstations").querySelector("[data-repo-state]")!;
    expect(workstationsState.className).toContain("text-warn");
    expect(workstationsState.textContent).toBe("eval failed");
    expect(screen.getByRole("alert").textContent).toContain("timed out");
  });

  const LONG_ERROR = Array.from({ length: 40 }, (_, i) => `error: line ${i}`).join("\n");

  it("keeps a long eval error out of the pill, in full in an alert", () => {
    const snap = twoRepoSnap();
    snap.repos = [repoView({ name: "servers" }), repoView({ name: "workstations", state: `eval failed: ${LONG_ERROR}` })];
    const { container } = show(snap);
    expect(repoTab(container, "workstations").textContent).toBe("workstationseval failed");
    const alert = screen.getByRole("alert");
    expect(alert.textContent).toContain("workstations: eval failed. The machines shown are from the last good");
    expect(alert.querySelector("details pre")!.textContent).toBe(LONG_ERROR);
  });

  it("shows the alert with only one repo", () => {
    const snap = twoRepoSnap();
    snap.hosts = [snap.hosts[0]];
    snap.channels = snap.channels.filter((c) => c.repo === "servers");
    snap.repos = [repoView({ name: "servers", state: "eval failed: timed out" })];
    show(snap);
    expect(screen.getByRole("alert").textContent).toContain("eval failed");
  });

  it("shows why a repo with no channels has none", () => {
    const snap = twoRepoSnap();
    snap.hosts = [snap.hosts[0]];
    snap.channels = snap.channels.filter((c) => c.repo === "servers");
    snap.repos = [repoView({ name: "servers" }), repoView({ name: "workstations", state: "no host list: boom" })];
    const { container } = show(snap);
    expect(screen.getByRole("alert").textContent).toContain("workstations: no host list.");
    expect(screen.getByRole("alert").textContent).toContain("boom");
    expect((repoTab(container, "workstations") as HTMLButtonElement).disabled).toBe(true);
  });

  it("keeps separate channel histories and promote pairs for the same channel name in two repos", async () => {
    const { container } = show(twoRepoSnap());
    // servers defaults to its promote target "stable" (head b), with its own promote button.
    expect(container.textContent).toContain(shortRev("b".repeat(40)));
    expect(container.textContent).not.toContain(shortRev("d".repeat(40)));
    expect([...container.querySelectorAll("button")].some((b) => b.textContent?.includes("Promote"))).toBe(true);

    await clickTab(repoTab(container, "workstations"));
    // workstations has no promote pair configured in this fixture, and defaults to its first
    // channel "unstable" (head c) since it has no promote target to prefer.
    expect(container.textContent).toContain(shortRev("c".repeat(40)));
    expect(container.textContent).not.toContain(shortRev("b".repeat(40)));
    expect([...container.querySelectorAll("button")].some((b) => b.textContent?.includes("Promote"))).toBe(false);
  });

  it("looks exactly as today when the server's snapshot has no repos field at all", () => {
    const oldServerSnap: Snapshot = {
      hosts: [host({ name: "desktop", channel: "unstable" }), host({ name: "router", channel: "stable" })],
      channels: [
        { name: "unstable", head: "a".repeat(40), head_subject: "a", build: null },
        { name: "stable", head: "b".repeat(40), head_subject: "b", build: null },
      ],
      promote_candidate: "a".repeat(40),
      promote: { from: "unstable", to: "stable" },
      viewer: "alice@example.com",
      demo: false,
      services: [],
    } as unknown as Snapshot; // an old server never sends `repos` at all
    const { container } = show(oldServerSnap);
    // No repo tabs for the single implicit "default" repo, and both its machines show (the
    // Machines table is repo-wide, not channel-scoped).
    expect(container.querySelector('[role="tablist"][aria-label="Repo"]')).toBeNull();
    expect(container.textContent).toContain("desktop");
    expect(container.textContent).toContain("router");
    const headings = [...container.querySelectorAll("h2")].map((h) => h.textContent);
    expect(headings).toEqual(["Machines", "Audit"]);
  });
});

describe("promote acts on its own repo", () => {
  class FakeSocket {
    static all: FakeSocket[] = [];
    onopen: (() => void) | null = null;
    onclose: (() => void) | null = null;
    onmessage: ((e: { data: unknown }) => void) | null = null;
    onerror: (() => void) | null = null;
    constructor(readonly url: string) {
      FakeSocket.all.push(this);
    }
    close() {}
  }

  type Recorded = { url: string; body: unknown };
  let calls: Recorded[];

  async function flush() {
    await act(async () => {
      for (let i = 0; i < 5; i++) await new Promise((r) => setTimeout(r));
    });
  }

  beforeEach(() => {
    FakeSocket.all = [];
    calls = [];
    vi.stubGlobal("WebSocket", FakeSocket);
    vi.stubGlobal(
      "fetch",
      vi.fn((url: string, init?: RequestInit) => {
        if (url === "/api/me") return Promise.resolve(Response.json(me({})));
        if (init?.method === "POST") {
          calls.push({ url, body: init.body ? JSON.parse(init.body as string) : null });
          return Promise.resolve(Response.json({ commit: "" }));
        }
        return Promise.reject(new Error(`unexpected ${url}`));
      }),
    );
  });
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  const SERVERS_CANDIDATE = "a".repeat(40);
  const WORKSTATIONS_CANDIDATE = "c".repeat(40);
  const pair = { from: "unstable", to: "stable" };
  const channelsServers: ChannelView[] = [
    { name: "unstable", repo: "servers", head: SERVERS_CANDIDATE, head_subject: "s", build: null },
    { name: "stable", repo: "servers", head: "b".repeat(40), head_subject: "old", build: null },
  ];
  const channelsWorkstations: ChannelView[] = [
    { name: "unstable", repo: "workstations", head: WORKSTATIONS_CANDIDATE, head_subject: "w", build: null },
    { name: "stable", repo: "workstations", head: "d".repeat(40), head_subject: "old", build: null },
  ];

  async function promoteCard(candidate: string) {
    fireEvent.click(await screen.findByRole("button", { name: `Promote ${shortRev(candidate)}` }));
    await screen.findByRole("dialog");
    fireEvent.click(screen.getAllByRole("button", { name: `Promote ${shortRev(candidate)}` }).at(-1)!);
    await vi.waitFor(() => expect(calls.length).toBeGreaterThan(0));
  }

  it("posts to each card's own repo route with its own commit", async () => {
    render(
      <ConnectionProvider>
        <ChannelStrip channels={channelsServers} pair={pair} candidate={SERVERS_CANDIDATE} repo="servers" now={NOW} />
      </ConnectionProvider>,
    );
    await promoteCard(SERVERS_CANDIDATE);
    expect(calls).toEqual([{ url: "/api/repos/servers/promote", body: { commit: SERVERS_CANDIDATE } }]);
    cleanup();

    calls = [];
    render(
      <ConnectionProvider>
        <ChannelStrip
          channels={channelsWorkstations}
          pair={pair}
          candidate={WORKSTATIONS_CANDIDATE}
          repo="workstations"
          now={NOW}
        />
      </ConnectionProvider>,
    );
    await promoteCard(WORKSTATIONS_CANDIDATE);
    expect(calls).toEqual([
      { url: "/api/repos/workstations/promote", body: { commit: WORKSTATIONS_CANDIDATE } },
    ]);
    await flush();
  });

  it("posts to the old unscoped route when no repo is named (single repo or an old server)", async () => {
    render(
      <ConnectionProvider>
        <ChannelStrip channels={channelsServers} pair={pair} candidate={SERVERS_CANDIDATE} now={NOW} />
      </ConnectionProvider>,
    );
    await promoteCard(SERVERS_CANDIDATE);
    expect(calls).toEqual([{ url: "/api/promote", body: { commit: SERVERS_CANDIDATE } }]);
    await flush();
  });
});

describe("promote waits for a good build", () => {
  const promoteButton = () => screen.getByRole("button", { name: `Promote ${shortRev("a".repeat(40))}` }) as HTMLButtonElement;

  it("is disabled with the reason while the server says the candidate is blocked", () => {
    const snap = twoRepoSnap();
    snap.repos = [
      repoView({ name: "servers", promote_candidate: "a".repeat(40), promote_blocked: "its build has not finished" }),
      snap.repos[1],
    ];
    const { container } = show(snap);
    expect(promoteButton().disabled).toBe(true);
    expect(container.querySelector("[data-promote-blocked]")!.textContent).toBe(
      "Promote waits for a good build: its build has not finished.",
    );
  });

  it("is offered once nothing blocks it", () => {
    const { container } = show(twoRepoSnap());
    expect(promoteButton().disabled).toBe(false);
    expect(container.querySelector("[data-promote-blocked]")).toBeNull();
  });
});
