// @vitest-environment jsdom
// The rail + inspector (design "Rail"): commit rows render with their build state, subject and
// age; machines pin under the commit they run, loud when failed or offline; selecting a commit
// or a machine drives the inspector, and the route carries the selection.
import { act, cleanup, fireEvent, render, screen } from "@testing-library/preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { BuildView } from "@/bindings/BuildView";
import type { ChannelView } from "@/bindings/ChannelView";
import { InspectorPane } from "@/components/rail/InspectorPane";
import { RailPane } from "@/components/rail/RailPane";
import { buildKind, defaultChannelOfRepo, hostsAt, newerBuilds, orphanHosts } from "@/lib/rail";
import { DashboardPage } from "@/pages/DashboardPage";
import { fleetHash, parseFleetRoute } from "@/lib/railRoute";
import { shortRev } from "@/lib/format";
import { fakeActions, host, NOW, withActions } from "./helpers";

afterEach(() => {
  cleanup();
  location.hash = "";
});

const HEAD = "a".repeat(40);
const PREV = "b".repeat(40);
const OLDER = "c".repeat(40);

const build = (over: Partial<BuildView>): BuildView => ({
  commit: HEAD,
  repo: "default",
  subject: "feat: a commit",
  building: [],
  head_of: ["stable"],
  cached_for: [],
  hosts: [{ name: "router", ok: true, path: "/nix/store/x", log: null, built_at: NOW - 60 }],
  finished_at: NOW - 60,
  ...over,
});

const channel = (name: string, head: string): ChannelView => ({
  name,
  repo: "default",
  head,
  head_subject: "feat: a commit",
  build: null,
});

function renderRail({
  builds,
  hosts,
  selection = { kind: "none" as const },
}: {
  builds: BuildView[];
  hosts: ReturnType<typeof host>[];
  selection?: Parameters<typeof RailPane>[0]["selection"];
}) {
  return render(
    withActions(
      fakeActions(),
      <>
        <RailPane
          repo="default"
          channel="stable"
          channels={[channel("stable", HEAD)]}
          channelView={channel("stable", HEAD)}
          builds={builds}
          hosts={hosts}
          pair={null}
          candidate={null}
          selection={selection}
          now={NOW}
          hidden={false}
        />
      </>,
    ),
  );
}

function renderInspector({
  builds,
  hosts,
  selection = { kind: "none" as const },
}: {
  builds: BuildView[];
  hosts: ReturnType<typeof host>[];
  selection?: Parameters<typeof InspectorPane>[0]["selection"];
}) {
  return render(
    withActions(
      fakeActions(),
      <InspectorPane
        repo="default"
        channel="stable"
        pair={null}
        hosts={hosts}
        builds={builds}
        selection={selection}
        now={NOW}
      />,
    ),
  );
}

describe("the rail's commit rows", () => {
  it("renders the hash, subject and age, newest first", () => {
    const { container } = renderRail({
      builds: [build({ commit: HEAD, subject: "feat: head" }), build({ commit: PREV, subject: "fix: prev", finished_at: NOW - 3600 })],
      hosts: [],
    });
    const rows = [...container.querySelectorAll("[data-commit]")];
    expect(rows.map((r) => r.getAttribute("data-commit"))).toEqual([HEAD, PREV]);
    expect(rows[0].textContent).toContain(shortRev(HEAD));
    expect(rows[0].textContent).toContain("feat: head");
    expect(rows[0].textContent).toContain("1m ago");
    expect(rows[1].textContent).toContain("1h ago");
  });

  it("marks a row failed when any of its hosts failed, ok when all built, cached with no results", () => {
    const { container } = renderRail({
      builds: [
        build({ commit: HEAD, hosts: [{ name: "router", ok: false, path: null, log: "boom", built_at: NOW }] }),
        build({ commit: PREV, hosts: [{ name: "router", ok: true, path: "/x", log: null, built_at: NOW }] }),
        build({ commit: OLDER, hosts: [] }),
      ],
      hosts: [],
    });
    const kindOf = (c: string) => container.querySelector(`[data-commit="${c}"]`)!.getAttribute("data-build");
    expect(kindOf(HEAD)).toBe("failed");
    expect(kindOf(PREV)).toBe("ok");
    expect(kindOf(OLDER)).toBe("cached");
  });

  it("pins the machines running a commit, loud when offline or apply failed", () => {
    const ok = host({ name: "cache", running: HEAD });
    const failed = host({ name: "router", running: HEAD, last_apply: { apply_id: "a1", commit: HEAD, state: "failed", skip_reason: null, message: "x", exit_code: 1, started_at: NOW, finished_at: NOW } });
    const offline = host({ name: "nas", running: HEAD, online: "off" });
    const { container } = renderRail({ builds: [build({ commit: HEAD })], hosts: [ok, failed, offline] });
    const row = container.querySelector(`[data-commit="${HEAD}"]`)!;
    expect(row.textContent).toContain("cache");
    expect(row.textContent).toContain("router");
    expect(row.textContent).toContain("nas");
    const pinClass = (name: string) =>
      [...row.querySelectorAll("span")].find((s) => s.textContent === name)!.className;
    expect(pinClass("cache")).not.toContain("text-bad");
    expect(pinClass("router")).toContain("text-bad");
    expect(pinClass("nas")).toContain("text-bad");
  });

  it("selecting a row navigates to that commit", () => {
    const { container } = renderRail({ builds: [build({ commit: HEAD })], hosts: [] });
    fireEvent.click(container.querySelector(`[data-commit="${HEAD}"]`)!);
    expect(location.hash).toBe(fleetHash("default", "stable", { kind: "commit", commit: HEAD }));
    expect(parseFleetRoute(location.hash)).toEqual({ repo: "default", channel: "stable", selection: { kind: "commit", commit: HEAD } });
  });
});

describe("the inspector's selection", () => {
  it("shows the Machines table when nothing is selected", () => {
    const { container } = renderInspector({
      builds: [build({ commit: HEAD })],
      hosts: [host({ name: "cache", channel: "stable" })],
    });
    expect(screen.getByText("Machines")).toBeTruthy();
    expect(container.textContent).toContain("cache");
    expect(screen.queryByText(/back to/)).toBeNull();
  });

  it("shows the commit's detail, with a back link, when a commit is selected", () => {
    const pinned = host({ name: "cache", running: HEAD });
    const { container } = renderInspector({
      builds: [build({ commit: HEAD, subject: "feat: the selected commit" })],
      hosts: [pinned],
      selection: { kind: "commit", commit: HEAD },
    });
    expect(container.querySelector("h2")!.textContent).toBe("feat: the selected commit");
    expect(screen.getByText("Machines pinned here")).toBeTruthy();
    const back = screen.getByText(/back to/);
    expect(back.getAttribute("href")).toBe(fleetHash("default", "stable"));
  });

  it("shows the machine's detail, with the newer builds, when a machine is selected", () => {
    const behind = host({ name: "nas", behind: 1 });
    const { container } = renderInspector({
      builds: [build({ commit: HEAD, subject: "feat: newest" })],
      hosts: [behind],
      selection: { kind: "machine", name: "nas" },
    });
    expect(container.querySelector("h2")!.textContent).toContain("nas");
    expect(screen.getByText("1 newer build shown, 1 commit behind")).toBeTruthy();
    expect(container.textContent).toContain("feat: newest");
  });
});

describe("lib/rail helpers", () => {
  it("buildKind: building beats failed beats ok beats cached", () => {
    expect(buildKind(build({ building: ["stable"] }), "default", "stable")).toBe("building");
    expect(buildKind(build({ hosts: [{ name: "a", ok: false, path: null, log: null, built_at: NOW }] }), "default", "stable")).toBe(
      "failed",
    );
    expect(buildKind(build({ hosts: [{ name: "a", ok: true, path: "/x", log: null, built_at: NOW }] }), "default", "stable")).toBe(
      "ok",
    );
    expect(buildKind(build({ hosts: [] }), "default", "stable")).toBe("cached");
  });

  it("hostsAt: only the hosts running exactly that commit", () => {
    const a = host({ name: "a", running: HEAD });
    const b = host({ name: "b", running: PREV });
    expect(hostsAt([a, b], HEAD)).toEqual([a]);
  });

  it("orphanHosts: hosts behind, running a commit outside the visible builds", () => {
    const inWindow = host({ name: "a", running: HEAD });
    const outside = host({ name: "atlas", running: OLDER, behind: 27 });
    const unknown = host({ name: "hephaestus", running: "unknown", behind: 3 });
    const noDistance = host({ name: "hermes", running: PREV, behind: null });
    const dirty = host({ name: "dirty", running: `${HEAD}-dirty`, behind: 1 });
    const hosts = [inWindow, outside, unknown, noDistance, dirty];
    expect(orphanHosts(hosts, "default", [build({ commit: HEAD })]).map((h) => h.name)).toEqual(["atlas"]);
  });

  it("hostsAt: pins a dirty machine under its commit", () => {
    const dirty = host({ name: "atlas", running: `${HEAD}-dirty` });
    expect(hostsAt([dirty], HEAD)).toEqual([dirty]);
  });

  // The rows of the live fleet the audit reported: `runs` is the running commit's position
  // among the repo's build rows (1-based), 0 for outside them.
  const rows = Array.from({ length: 11 }, (_, i) => build({ commit: `${i + 1}`.padStart(40, "0") }));
  for (const [name, behind, runs, shown] of [
    ["iris", 8, 4, 3],
    ["prod", 2, 2, 1],
    ["hestia", 20, 10, 9],
    ["cache", 82, 0, 11],
  ] as const) {
    it(`newerBuilds: ${name}, ${behind} behind, lists ${shown}`, () => {
      const running = runs === 0 ? OLDER : `${rows[runs - 1].commit}-dirty`;
      const newer = newerBuilds(rows, "default", { running, behind });
      expect(newer.builds).toEqual(rows.slice(0, shown));
      expect(newer.reachesRunning).toBe(runs !== 0);
    });
  }

  it("newerBuilds: nothing for an up to date or unknown machine", () => {
    expect(newerBuilds(rows, "default", { running: OLDER, behind: 0 }).builds).toEqual([]);
    expect(newerBuilds(rows, "default", { running: OLDER, behind: null }).builds).toEqual([]);
    expect(newerBuilds(rows, "default", { running: "unknown", behind: 3 }).builds).toEqual([]);
  });

  it("says how many newer builds are shown and how far behind the machine is", () => {
    renderInspector({
      builds: rows,
      hosts: [host({ name: "cache", running: OLDER, behind: 82 })],
      selection: { kind: "machine", name: "cache" },
    });
    expect(screen.getByText("11 newer builds shown, 82 commits behind")).toBeTruthy();
  });

  it("defaultChannelOfRepo: the promote target when it is one of the repo's channels, else the first", () => {
    const snap = {
      channels: [channel("unstable", HEAD), channel("stable", PREV)],
      repos: [{ name: "default", hosts: 0, state: "ok", heads: {}, promote: { from: "unstable", to: "stable" }, promote_candidate: null }],
      hosts: [],
      promote_candidate: null,
      promote: null,
      viewer: "a",
      demo: false,
      services: [],
    };
    expect(defaultChannelOfRepo(snap, "default")).toBe("stable");
    expect(defaultChannelOfRepo({ ...snap, repos: [] }, "default")).toBe("unstable");
  });
});

describe("a building commit of a named repo", () => {
  const repo = "workstations";
  const view = (building: string[]) => {
    const b = build({ repo, building, hosts: [], finished_at: null });
    const unstable = { ...channel("unstable", HEAD), repo };
    return render(
      withActions(
        fakeActions(),
        <>
          <RailPane repo={repo} channel="unstable" channels={[unstable]} channelView={unstable} builds={[b]}
            hosts={[]} pair={null} candidate={null} selection={{ kind: "none" }} now={NOW} hidden={false} />
          <InspectorPane repo={repo} channel="unstable" pair={null} hosts={[]} builds={[b]}
            selection={{ kind: "commit", commit: HEAD }} now={NOW} />
        </>,
      ),
    );
  };
  beforeEach(() => vi.stubGlobal("fetch", vi.fn(() => new Promise(() => {}))));
  afterEach(() => vi.unstubAllGlobals());

  it("reads as building in its row, the rail head and the detail view", () => {
    const { container } = view(["workstations:unstable"]);
    expect(container.querySelector(`[data-commit="${HEAD}"]`)!.getAttribute("data-build")).toBe("building");
    expect(screen.getByText("building…")).toBeTruthy();
    expect(screen.getByText("Building — no live progress yet.")).toBeTruthy();
    expect(screen.queryByText(/not built directly/)).toBeNull();
  });

  it("is not building when another repo's channel of the same name is", () => {
    const { container } = view(["servers:unstable"]);
    expect(container.querySelector(`[data-commit="${HEAD}"]`)!.getAttribute("data-build")).toBe("cached");
    expect(screen.queryByText("building…")).toBeNull();
    expect(screen.getByText(/not built directly/)).toBeTruthy();
  });
});

describe("the way to a machine", () => {
  const hosts = [host({ name: "cache", channel: "stable", behind: 82 }), host({ name: "router", channel: "unstable" })];
  const hrefs = (root: Element, layout: string, name: string) =>
    root.querySelector(`[data-layout="${layout}"] [data-host="${name}"] a`)?.getAttribute("href");

  it("links every machine's name in the table and in the cards", () => {
    const { container } = renderInspector({ builds: [], hosts });
    for (const layout of ["table", "cards"]) {
      expect(hrefs(container, layout, "cache")).toBe(fleetHash("default", "stable", { kind: "machine", name: "cache" }));
      expect(hrefs(container, layout, "router")).toBe(fleetHash("default", "unstable", { kind: "machine", name: "router" }));
    }
  });

  it("keeps the machine list on a phone when nothing is selected", () => {
    const { container } = renderInspector({ builds: [], hosts });
    for (let el = container.querySelector('[data-layout="cards"]'); el !== null; el = el.parentElement)
      expect(el.className).not.toContain("max-[900px]:hidden");
  });

  it("brings an opened machine into view on a narrow screen", () => {
    const scrolled = vi.fn();
    HTMLElement.prototype.scrollIntoView = scrolled;
    vi.stubGlobal("matchMedia", () => ({ matches: true }));
    renderInspector({ builds: [], hosts });
    expect(scrolled).not.toHaveBeenCalled();
    cleanup();
    renderInspector({ builds: [], hosts, selection: { kind: "machine", name: "cache" } });
    expect(scrolled).toHaveBeenCalledOnce();
    vi.unstubAllGlobals();
  });
});

describe("the fleet page without a build history", () => {
  const snapshot = {
    hosts: [host({ name: "cache", channel: "stable", running: OLDER, behind: 4 })],
    channels: [channel("stable", HEAD)],
    repos: [],
    promote_candidate: null,
    promote: null,
    viewer: "alice",
    demo: false,
    services: [],
  };
  const show = async (respond: () => Promise<Response>) => {
    vi.stubGlobal("fetch", vi.fn(respond));
    const r = render(withActions(fakeActions(), <DashboardPage />, { snapshot }));
    await act(() => new Promise<void>((done) => setTimeout(done, 10)));
    return r;
  };
  const claims = /No build history yet|older than this history|not found|not in the mirror/;
  afterEach(() => vi.unstubAllGlobals());

  for (const [name, respond, note] of [
    ["is loading", () => new Promise<Response>(() => {}), "Loading build history"],
    ["failed", () => Promise.resolve(new Response('{"error":"boom"}', { status: 500 })), "Can't load the build history, retrying: boom"],
  ] as const) {
    it(`says it ${name}, in the rail and for a linked commit`, async () => {
      location.hash = fleetHash("default", "stable", { kind: "commit", commit: PREV });
      const { container } = await show(respond);
      expect(screen.getAllByText(note)).toHaveLength(2);
      expect(container.textContent).not.toMatch(claims);
    });
  }
});

describe("the fleet page's controls and layout", () => {
  it("fills only the channel's apply button among a page of machines behind", () => {
    const hosts = ["a", "b", "c"].map((name) => host({ name, channel: "stable", behind: 2 }));
    const { container } = renderInspector({ builds: [], hosts });
    const filled = [...container.querySelectorAll('button[data-variant="default"]')];
    expect(filled.map((b) => b.textContent)).toEqual(["Apply newest · 3 machines"]);
  });

  it("keeps the filled button on a machine's own view", () => {
    const { container } = renderInspector({
      builds: [],
      hosts: [host({ name: "a", behind: 2 })],
      selection: { kind: "machine", name: "a" },
    });
    expect(container.querySelector('button[data-variant="default"]')!.textContent).toBe("Apply newest");
  });

  it("goes to two panes at the width where one is hidden, not before", () => {
    const snapshot = {
      hosts: [host({ name: "cache", channel: "stable" })],
      channels: [channel("stable", HEAD)],
      repos: [],
      promote_candidate: null,
      promote: null,
      viewer: "alice",
      demo: false,
      services: [],
    };
    vi.stubGlobal("fetch", vi.fn(() => new Promise(() => {})));
    const { container } = render(withActions(fakeActions(), <DashboardPage />, { snapshot }));
    const panes = container.querySelector('[class*="flex-row"]')!;
    expect(panes.className).toContain("min-[900px]:flex-row");
    expect(container.innerHTML).not.toContain("md:");
    vi.unstubAllGlobals();
  });

  it("reads a mistyped hash without throwing", () => {
    expect(parseFleetRoute("#/%")).toEqual({ repo: "%", channel: null, selection: { kind: "none" } });
    expect(parseFleetRoute("#/default/stable/machine/%E0%A4")).toEqual({
      repo: "default",
      channel: "stable",
      selection: { kind: "machine", name: "%E0%A4" },
    });
  });
});

describe("the channel's apply confirmation", () => {
  const hosts = [
    host({ name: "router", channel: "stable", behind: 2 }),
    host({ name: "cache", channel: "stable", behind: 0 }),
    host({ name: "monitor", channel: "stable", behind: null, online: "off" }),
    host({ name: "laptop", channel: "unstable", behind: 9 }),
  ];
  const show = (all = hosts) => {
    const actions = fakeActions();
    render(
      withActions(actions, <InspectorPane repo="default" channel="stable" pair={null} hosts={all} builds={[]}
        selection={{ kind: "none" }} now={NOW} />),
    );
    return actions;
  };

  it("counts the machines it targets and lists exactly the ones it then sends", async () => {
    const actions = show();
    fireEvent.click(screen.getByRole("button", { name: "Apply newest · 2 machines" }));
    const dialog = await screen.findByRole("dialog");
    expect(actions.applyChannel).not.toHaveBeenCalled();
    const listed = [...dialog.querySelectorAll("[data-target]")].map((li) => li.getAttribute("data-target"));
    expect(listed).toEqual(["monitor", "router"]);
    fireEvent.click(screen.getByRole("button", { name: "Apply to 2 machines" }));
    expect(actions.applyChannel).toHaveBeenCalledWith("stable", undefined, listed);
  });

  it("offers nothing when every machine of the channel is up to date", () => {
    show([hosts[1], hosts[3]]);
    expect((screen.getByRole("button", { name: "All up to date" }) as HTMLButtonElement).disabled).toBe(true);
  });
});

describe("what is loud in the rail", () => {
  const failed = { apply_id: "a1", commit: HEAD, state: "failed", skip_reason: null, message: "switch broke", exit_code: 1, started_at: NOW, finished_at: NOW } as const;
  const hosts = [
    host({ name: "sleeper", role: "workstation", online: "off", running: HEAD }),
    host({ name: "apollo", role: "workstation", online: "off", running: HEAD, last_apply: failed }),
    host({ name: "nas", role: "server", online: "off", running: HEAD }),
    host({ name: "dirty", running: HEAD, last_apply: { ...failed, state: "skipped", skip_reason: "dirty" } }),
    host({ name: "mute", online: "agent_unreachable", running: HEAD }),
  ];

  it("keeps an off workstation quiet, and says a failed apply even on a machine that is off", () => {
    const { container } = renderRail({ builds: [build({ commit: HEAD })], hosts });
    const rows = [...container.querySelectorAll("[data-problem]")].map((row) => [
      row.textContent,
      row.className.includes("text-bad") ? "bad" : "warn",
    ]);
    expect(rows).toEqual([
      ["apollo — apply failed", "bad"],
      ["nas — offline", "bad"],
      ["dirty — apply skipped", "warn"],
      ["mute — agent not answering", "warn"],
    ]);
    const pins = [...container.querySelectorAll(`[data-commit="${HEAD}"] span`)];
    const pin = (name: string) => pins.find((s) => s.textContent === name)!.className;
    expect(pin("sleeper")).toContain("text-faint");
    expect(pin("apollo")).toContain("text-bad");
    expect(pin("nas")).toContain("text-bad");
  });

  it("shows the failed apply of an off machine on its own view, the off note quiet", () => {
    const { container } = renderInspector({ builds: [], hosts, selection: { kind: "machine", name: "apollo" } });
    expect(screen.getByText("Last apply failed: switch broke").className).toContain("text-bad");
    const off = [...container.querySelectorAll("div")].find((d) => d.textContent!.startsWith("Offline since") && d.children.length === 0)!;
    expect(off.className).toContain("text-muted");
  });
});

describe("an apply while the head is building", () => {
  const snapshot = (commit: string) => ({
    hosts: [],
    channels: [{ ...channel("stable", HEAD), build: { commit, state: "building", failed_hosts: [], finished_at: null } }],
    repos: [],
    promote_candidate: null,
    promote: null,
    viewer: "alice",
    demo: false,
    services: [],
  });
  const press = async (commit: string) => {
    const actions = fakeActions();
    const never = () => new Promise<void>(() => {});
    actions.applyHost.mockImplementation(never);
    actions.applyChannel.mockImplementation(never);
    const hosts = [host({ name: "router", channel: "stable", behind: 2 })];
    render(
      withActions(
        actions,
        <InspectorPane repo="default" channel="stable" pair={null} hosts={hosts} builds={[]} selection={{ kind: "none" }} now={NOW} />,
        { snapshot: snapshot(commit) },
      ),
    );
    fireEvent.click(screen.getByRole("button", { name: "Apply newest · 1 machine" }));
    await screen.findByRole("dialog");
    fireEvent.click(screen.getByRole("button", { name: "Apply to 1 machine" }));
    const row = document.querySelector('[data-layout="table"] [data-host="router"]')!;
    const button = [...row.querySelectorAll("button")].find((b) => b.textContent === "Apply newest")!;
    await act(async () => {
      fireEvent.click(button);
    });
    return button;
  };

  it("says both buttons are waiting for the build", async () => {
    const button = await press(HEAD);
    expect(button.textContent).toBe("Waiting for build");
    expect(screen.getAllByRole("button", { name: "Waiting for build", hidden: true })).toHaveLength(2);
  });

  it("does not, while another commit is being built", async () => {
    const button = await press(PREV);
    expect(button.textContent).toBe("Sending");
    expect(screen.queryByRole("button", { name: "Waiting for build", hidden: true })).toBeNull();
  });
});

describe("labels on the fleet page", () => {
  it("keeps the wordmark the page's only h1", () => {
    for (const selection of [{ kind: "none" }, { kind: "commit", commit: HEAD }, { kind: "machine", name: "a" }] as const) {
      const { container } = renderInspector({ builds: [], hosts: [host({ name: "a" })], selection });
      expect(container.querySelector("h1")).toBeNull();
      cleanup();
    }
  });

  it("says whether a pinned machine is online, not a bare age", () => {
    const { container } = renderInspector({
      builds: [build({})],
      hosts: [host({ name: "a", running: HEAD }), host({ name: "b", running: HEAD, online: "off", last_seen: NOW - 7200 })],
      selection: { kind: "commit", commit: HEAD },
    });
    expect([...container.querySelectorAll("li")].map((li) => li.textContent)).toEqual(
      expect.arrayContaining(["aOnline", "bOff · last seen 2h ago"]),
    );
  });
});

describe("the machine table just above the two-pane width", () => {
  it("shortens a row's idle apply to its icon, keeping its name, but not the card's", () => {
    const { container } = renderInspector({ builds: [], hosts: [host({ name: "a", behind: 2 })] });
    const label = (layout: string) =>
      [...container.querySelectorAll(`[data-layout="${layout}"] [data-host="a"] button`)].at(-1)!.querySelector("span")!;
    expect(label("table").className).toContain("max-[1000px]:sr-only");
    expect(label("table").textContent).toBe("Apply newest");
    expect(label("cards").className).not.toContain("sr-only");
  });
});
