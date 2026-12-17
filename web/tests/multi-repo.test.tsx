// @vitest-environment jsdom
// Several repos on the dashboard (design 6.4): one section per repo, keyed and routed by
// (repo, name) so same-named channels in different repos never collide.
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

afterEach(cleanup);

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

function sectionFor(container: Element, repoName: string): Element {
  const section = container.querySelector(`section[aria-label="${repoName}"]`);
  if (section === null) throw new Error(`no section for ${repoName}`);
  return section;
}

describe("several repos on the dashboard", () => {
  it("renders one section per repo, in snapshot order, each with only its own hosts", () => {
    const { container } = show(twoRepoSnap());
    // One heading per repo (snapshot order), then Audit: never two sections per repo.
    const headings = [...container.querySelectorAll("h2")];
    expect(headings).toHaveLength(3);
    expect(headings[0].textContent).toMatch(/^servers/);
    expect(headings[1].textContent).toMatch(/^workstations/);
    expect(headings[2].textContent).toBe("Audit");
    const servers = sectionFor(container, "servers");
    const workstations = sectionFor(container, "workstations");
    expect(servers.textContent).toContain("atlas");
    expect(servers.textContent).not.toContain("laptop");
    expect(workstations.textContent).toContain("laptop");
    expect(workstations.textContent).not.toContain("atlas");
  });

  it("turns a repo's state line amber when it is not ok", () => {
    const snap = twoRepoSnap();
    snap.repos = [
      repoView({ name: "servers", state: "ok" }),
      repoView({ name: "workstations", state: "eval failed: timed out", promote: null, promote_candidate: null }),
    ];
    const { container } = show(snap);
    const serversState = sectionFor(container, "servers").querySelector("[data-repo-state]")!;
    const workstationsState = sectionFor(container, "workstations").querySelector("[data-repo-state]")!;
    expect(serversState.className).not.toContain("text-warn");
    expect(workstationsState.className).toContain("text-warn");
    expect(workstationsState.textContent).toBe("eval failed: timed out");
  });

  it("keeps separate cards for the same channel name in two repos", () => {
    const { container } = show(twoRepoSnap());
    const servers = sectionFor(container, "servers");
    const workstations = sectionFor(container, "workstations");
    expect(servers.querySelectorAll('[data-channel="stable"]')).toHaveLength(1);
    expect(workstations.querySelectorAll('[data-channel="stable"]')).toHaveLength(1);
    // Each repo's own head commit shows under its own card, never the other repo's.
    expect(servers.textContent).toContain(shortRev("b".repeat(40)));
    expect(servers.textContent).not.toContain(shortRev("d".repeat(40)));
    expect(workstations.textContent).toContain(shortRev("d".repeat(40)));
    expect(workstations.textContent).not.toContain(shortRev("b".repeat(40)));
    // Each repo's own promote pair decides its own promote card: servers has one configured,
    // workstations (promote off in this fixture) gets none at all.
    const buttonText = (s: Element) => [...s.querySelectorAll("button")].map((b) => b.textContent);
    expect(buttonText(servers).some((t) => t?.includes("Promote"))).toBe(true);
    expect(buttonText(workstations).some((t) => t?.includes("Promote"))).toBe(false);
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
    const headings = [...container.querySelectorAll("h2")].map((h) => h.textContent);
    expect(headings).toEqual(["Channels", "Machines", "Audit"]);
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
