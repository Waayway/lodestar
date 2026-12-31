// @vitest-environment jsdom
// State display: every state shows the right colour, icon and words.
import { act, cleanup, fireEvent, render, screen } from "@testing-library/preact";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ApplyRecord } from "@/bindings/ApplyRecord";
import type { HostView } from "@/bindings/HostView";
import type { Snapshot } from "@/bindings/Snapshot";
import { BehindCount } from "@/components/fleet/BehindCount";
import { RunningInfo } from "@/components/fleet/HostParts";
import { HostRow } from "@/components/fleet/HostRow";
import { HostTable } from "@/components/fleet/HostTable";
import { LivePill } from "@/components/fleet/LivePill";
import { OnlineState } from "@/components/fleet/OnlineState";
import { StatusBadge } from "@/components/fleet/StatusBadge";
import { BrandIcon } from "@/icons/BrandIcon";
import type { GroupMode } from "@/lib/format";
import { GROUP_KEY } from "@/lib/groupMode";
import { DashboardPage } from "@/pages/DashboardPage";
import { apply, fakeActions, host, iconOf, NOW, REV, withActions } from "./helpers";

/** The Lucide icon on an svg element itself, by its `lucide-<name>` class (cf. `iconOf`, which
 * looks for a descendant svg instead — the machine-kind cluster's children are the icons). */
const svgIconOf = (el: Element) => [...el.classList].find((c) => c.startsWith("lucide-") && c !== "lucide-icon");

function renderRow(h: HostView, actions = fakeActions()) {
  const r = render(
    withActions(
      actions,
      <table>
        <tbody>
          <HostRow host={h} now={NOW} channelRole="unstable" />
        </tbody>
      </table>,
    ),
  );
  return { ...r, actions };
}

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("StatusBadge", () => {
  const cases: [ApplyRecord | null, string, string, string][] = [
    [apply({ state: "ok" }), "ok", "Applied", "lucide-check"],
    [apply({ state: "running", finished_at: null }), "running", "Applying", "lucide-rotate-cw"],
    [apply({ state: "skipped", skip_reason: "dirty" }), "skipped", "Skipped: local changes in the checkout", "lucide-pen-line"],
    [apply({ state: "failed", exit_code: 1, message: "nix build failed" }), "failed", "Build failed (exit 1)", "lucide-circle-x"],
    [null, "idle", "Never applied", "lucide-circle-dashed"],
  ];
  for (const [rec, state, text, icon] of cases) {
    it(`${state}: "${text}"`, () => {
      const { container } = render(<StatusBadge apply={rec} />);
      const badge = container.querySelector("[data-slot=badge]")!;
      expect(badge.getAttribute("data-state")).toBe(state);
      expect(badge.textContent).toBe(text);
      expect(iconOf(badge)).toBe(icon);
    });
  }
  it("spins only while building", () => {
    const running = render(<StatusBadge apply={apply({ state: "running" })} />).container;
    expect(running.querySelector("svg")!.classList.contains("animate-spin")).toBe(true);
    cleanup();
    const ok = render(<StatusBadge apply={apply({ state: "ok" })} />).container;
    expect(ok.querySelector("svg")!.classList.contains("animate-spin")).toBe(false);
  });
  it("names the checkout path when skipped for local changes", () => {
    render(<StatusBadge apply={apply({ state: "skipped", skip_reason: "dirty" })} flakePath="/home/alice/infra" />);
    expect(screen.getByText("Skipped: local changes in /home/alice/infra")).toBeTruthy();
  });
});

describe("OnlineState", () => {
  it("online: a dot and Online", () => {
    const { container } = render(<OnlineState host={{ online: "on", last_seen: null }} now={NOW} />);
    expect(container.textContent).toBe("Online");
    expect(container.querySelector("svg")).toBeNull();
  });
  it("agent not answering: warn colour and the wifi-off icon", () => {
    const { container } = render(<OnlineState host={{ online: "agent_unreachable", last_seen: null }} now={NOW} />);
    const el = container.firstElementChild!;
    expect(el.textContent).toBe("Agent not answering");
    expect(el.classList.contains("text-warn")).toBe(true);
    expect(iconOf(el)).toBe("lucide-wifi-off");
  });
  it("off: muted, the power icon and when it was last seen", () => {
    const { container } = render(<OnlineState host={{ online: "off", last_seen: NOW - 7200 }} now={NOW} />);
    const el = container.firstElementChild!;
    expect(el.textContent).toBe("Off · last seen 2h ago");
    expect(el.classList.contains("text-muted")).toBe(true);
    expect(iconOf(el)).toBe("lucide-power");
  });
});

describe("HostRow display", () => {
  it("shows the machine, its kind cluster, channel, status and when it last applied", () => {
    renderRow(
      host({
        os: "darwin",
        role: "workstation",
        location: "home",
        behind: 3,
        last_apply: apply({ state: "failed", exit_code: 1, message: "nix build failed" }),
      }),
    );
    const row = document.querySelector("tr")!;
    expect(row.getAttribute("data-tone")).toBe("failed");
    expect(screen.getByText("desktop")).toBeTruthy();
    // The machine-kind cluster (ICONS_ADDENDUM.md): role, location, then an apple for darwin.
    const cluster = screen.getByRole("img", { name: "workstation · home · macOS" });
    expect([...cluster.children].map(svgIconOf)).toEqual(["lucide-laptop", "lucide-house", "lucide-apple"]);
    expect(row.querySelector("[data-role=unstable]")!.textContent).toBe("unstable");
    expect(row.querySelector("[data-status]")!.getAttribute("data-status")).toBe("failed");
    expect(screen.getByText("Build failed (exit 1)")).toBeTruthy();
    // 10m ago, from the fixture's started_at.
    expect(screen.getByText("10m ago")).toBeTruthy();
  });

  it("leaves the running commit and the tracked software out of the row", () => {
    const { container } = renderRow(
      host({ running: `${REV}-dirty`, running_dirty: true, versions: { tailscale: "1.90.0" } }),
    );
    expect(screen.queryByText("dirty")).toBeNull();
    expect(container.textContent).not.toContain("1.90.0");
  });

  it("the kind cluster is a quiet server at home when the host says nothing, linux gets no third glyph", () => {
    renderRow(host({ os: "nixos", role: null, location: null }));
    const cluster = screen.getByRole("img", { name: "server · home" });
    expect([...cluster.children].map(svgIconOf)).toEqual(["lucide-server", "lucide-house"]);
    // Neutral grey always, never the OS/state tint Control Room used.
    expect(cluster.className).toContain("text-faint");
  });

  it("gives a non-home location the cloud mark, same neutral colour as home", () => {
    renderRow(host({ location: "hetzner" }));
    const cluster = screen.getByRole("img", { name: "server · hetzner" });
    expect([...cluster.children].map(svgIconOf)).toContain("lucide-cloud");
    expect(cluster.className).toContain("text-faint");
    expect(cluster.className).not.toContain("text-hetzner");
  });
});

describe("HostStatus: one status per machine", () => {
  const statusOf = (h: Partial<HostView>) => {
    const { container } = renderRow(host(h));
    const box = container.querySelector("[data-slot=host-status]")!;
    const el = box.querySelector("[data-status]")!;
    return { state: el.getAttribute("data-status"), text: el.textContent, icon: iconOf(el), box, container };
  };

  // The order the mockup sets: what is happening or broken beats where the machine stands.
  const cases: [string, Partial<HostView>, string, string, string][] = [
    [
      "applying wins over everything",
      { online: "off", behind: 9, last_apply: apply({ state: "running", finished_at: null }) },
      "running",
      "Applying",
      "lucide-rotate-cw",
    ],
    [
      "failed before not answering",
      { online: "agent_unreachable", last_apply: apply({ state: "failed", exit_code: 4 }) },
      "failed",
      "Failed (exit 4)",
      "lucide-circle-x",
    ],
    [
      "skipped before off",
      { online: "off", last_apply: apply({ state: "skipped", skip_reason: "dirty" }) },
      "skipped",
      "Skipped: local changes in the checkout",
      "lucide-pen-line",
    ],
    ["not answering before off", { online: "agent_unreachable" }, "warn", "Agent not answering", "lucide-wifi-off"],
    ["off", { online: "off", last_seen: NOW - 7200 }, "off", "Off · last seen 2h ago", "lucide-power"],
    ["up to date", { behind: 0 }, "ok", "Up to date", "lucide-check"],
    ["applied but behind", { behind: 11, last_apply: apply({ state: "ok" }) }, "idle", "Applied", "lucide-check"],
    ["never applied", { behind: 11 }, "unknown", "Never applied", "lucide-circle-dashed"],
    ["distance unknown", { behind: null }, "unknown", "Unknown", "lucide-circle-dashed"],
  ];

  for (const [name, over, state, text, icon] of cases) {
    it(name, () => {
      const s = statusOf(over);
      expect([s.state, s.text, s.icon]).toEqual([state, text, icon]);
    });
  }

  it("notes how far behind only when nothing else is wrong", () => {
    expect(statusOf({ behind: 11 }).container.textContent).toContain("11 behind");
    expect(statusOf({ behind: 0 }).container.textContent).not.toContain("behind");
    cleanup();
    expect(
      statusOf({ behind: 11, last_apply: apply({ state: "failed" }) }).container.textContent,
    ).not.toContain("11 behind");
  });

  it("is a badge for anything to act on, and quiet muted text when the machine is off", () => {
    const off = statusOf({ online: "off" });
    expect(off.box.querySelector("[data-slot=badge]")).toBeNull();
    expect(off.box.querySelector("[data-status]")!.className).toContain("text-muted");
    cleanup();
    const failed = statusOf({ last_apply: apply({ state: "failed" }) });
    expect(failed.box.querySelector("[data-slot=badge]")!.getAttribute("data-tone")).toBe("bad");
  });

  it("draws a machine whose agent cannot tell what it runs without a hash or a checkout warning", () => {
    const h = host({
      running: "unknown",
      behind: null,
      checkout: { flake_path: "/home/alice/infra", branch: "main", head: REV, dirty: false, untracked: 0, ahead: 0, last_fetch_at: null },
    });
    const { container } = render(withActions(fakeActions(), <RunningInfo host={h} />));
    expect(container.querySelector("[title=unknown]")).toBeNull();
    expect(screen.getByText("unknown")).toBeTruthy();
    expect(container.textContent).not.toContain("checkout is not the running system");
  });

  it("draws the state stripe from hostTone, none for an idle machine", () => {
    renderRow(host({ online: "off", last_apply: apply({ state: "failed" }) }));
    let cell = document.querySelector("td")!;
    expect(document.querySelector("tr")!.getAttribute("data-tone")).toBe("failed");
    expect(cell.className).toContain("shadow-[inset_3px_0_0_var(--bad)]");
    cleanup();
    renderRow(host({ behind: 2 }));
    cell = document.querySelector("td")!;
    expect(cell.className).not.toContain("shadow-");
  });
});

describe("BehindCount", () => {
  it("is green at zero, amber behind, muted unknown", () => {
    const { container } = render(
      <>
        <BehindCount behind={0} />
        <BehindCount behind={4} />
        <BehindCount behind={null} />
      </>,
    );
    const [zero, some, unknown] = container.querySelectorAll("span");
    expect([zero.textContent, zero.className.includes("text-ok")]).toEqual(["up to date", true]);
    expect([some.textContent, some.className.includes("text-warn")]).toEqual(["4 behind", true]);
    expect([unknown.textContent, unknown.className.includes("text-muted")]).toEqual(["unknown", true]);
  });
});

describe("LivePill", () => {
  it("counts down visibly but announces only the state", async () => {
    vi.useFakeTimers();
    const retryAt = Date.now() + 5000;
    render(<LivePill feed={{ kind: "waiting", retryAt }} />);
    const status = screen.getByRole("status");
    expect(status.textContent).toBe("Disconnected, retrying");
    expect(document.body.textContent).toContain("Disconnected · retry in 5s");
    await act(() => {
      vi.advanceTimersByTime(2000);
    });
    expect(document.body.textContent).toContain("Disconnected · retry in 3s");
    expect(screen.getByRole("status").textContent).toBe("Disconnected, retrying");
    expect(screen.getByText(/retry in 3s/).getAttribute("aria-hidden")).toBe("true");
  });
  it("live and no access", () => {
    render(<LivePill feed={{ kind: "live" }} />);
    expect(screen.getByRole("status").textContent).toBe("Live");
    cleanup();
    render(<LivePill feed={{ kind: "forbidden" }} />);
    expect(screen.getByRole("status").textContent).toBe("No access");
  });
});

describe("BrandIcon", () => {
  it("draws NixOS in --nix and Apple in the text colour, labelled", () => {
    const { container } = render(
      <>
        <BrandIcon brand="nixos" />
        <BrandIcon brand="apple" />
      </>,
    );
    const [nix, apple] = container.querySelectorAll("svg");
    expect(nix.getAttribute("aria-label")).toBe("NixOS");
    expect(nix.classList.contains("text-nix")).toBe(true);
    expect(apple.getAttribute("aria-label")).toBe("macOS");
    expect(apple.getAttribute("fill")).toBe("currentColor");
    expect(nix.querySelector("path")!.getAttribute("d")!.length).toBeGreaterThan(50);
  });
});

describe("Machines layout", () => {
  const hosts: HostView[] = [
    host({ name: "nixos-manager", channel: "stable", last_activation: { line: 1, time: NOW - 7200, store_path: "/nix/store/x", revision: REV, generation: 11, trigger: "apply:a1", sudo_user: null } }),
    host({ name: "laptop", os: "darwin", last_apply: apply({ state: "failed", exit_code: 1, message: "nix build failed" }) }),
  ];
  const renderTable = () =>
    render(
      withActions(
        fakeActions(),
        <HostTable hosts={hosts} now={NOW} promote={{ from: "unstable", to: "stable" }} mode="status" />,
      ),
    );

  it("is a four-column table from 900 px and a card list below, with no minimum width", () => {
    const { container } = renderTable();
    const box = container.querySelector("[data-slot=table-container]")!;
    expect(box.className).toContain("hidden");
    expect(box.className).toContain("min-[900px]:block");
    const table = box.querySelector("table")!;
    expect(table.className).not.toMatch(/min-w-/);
    expect([...table.querySelectorAll("thead th")].map((th) => th.textContent)).toEqual([
      "Machine",
      "Status",
      "Last apply",
      "Actions",
    ]);
    expect(table.querySelectorAll("tbody tr[data-host]")[0].querySelectorAll("td")).toHaveLength(4);
    const cards = container.querySelector("[data-layout=cards]")!;
    expect(cards.className).toContain("min-[900px]:hidden");
    // By status section first (laptop's apply failed), then by channel and name, like the table.
    expect([...cards.querySelectorAll("li")].map((li) => li.getAttribute("data-host"))).toEqual([
      "laptop",
      "nixos-manager",
    ]);
  });

  it("keeps names whole and shows the channel beside the name in both layouts", () => {
    const { container } = renderTable();
    for (const scope of [container.querySelector("table")!, container.querySelector("[data-layout=cards]")!]) {
      const row = scope.querySelector("[data-host=nixos-manager]")!;
      const name = [...row.querySelectorAll("a")].find((a) => a.textContent === "nixos-manager")!;
      expect(name.className).toContain("whitespace-nowrap");
      expect(row.querySelector("[data-role=stable]")!.textContent).toBe("stable");
    }
  });

  it("cards keep the detail the dense row leaves out, and a full-width apply button", () => {
    const { container } = renderTable();
    const card = container.querySelector("[data-layout=cards] [data-host=nixos-manager]")!;
    for (const field of ["Online", "Running", "Behind", "Last apply", "Last activation"])
      expect(card.textContent).toContain(field);
    expect(card.textContent).toContain("2h ago · 0123456 · Lodestar apply · gen 11");
    const applyBtn = [...card.querySelectorAll("button")].find((b) => b.textContent === "Apply newest")!;
    expect(applyBtn.className).toContain("flex-1");
  });

  it("the table row's status tooltip carries the message and the last activation", async () => {
    // jsdom has no ResizeObserver; Radix's popper measures the tooltip with one.
    vi.stubGlobal(
      "ResizeObserver",
      class {
        observe() {}
        unobserve() {}
        disconnect() {}
      },
    );
    const { container } = renderTable();
    const row = container.querySelector("table [data-host=laptop]")!;
    const trigger = row.querySelector("[data-status]")!.parentElement!;
    fireEvent.pointerMove(trigger, { pointerType: "mouse" });
    const tip = await screen.findByRole("tooltip");
    expect(tip.textContent).toContain("Build failed (exit 1)");
    expect(tip.textContent).toContain("nix build failed");
    expect(tip.textContent).toContain("Last activation: none recorded");
    // The commit and duration the row no longer shows are here instead.
    expect(tip.textContent).toContain("0123456 · 10m ago");
    expect(tip.textContent).toContain("Behind: up to date");
  });
});

describe("Machines status sections", () => {
  // One machine per section, plus a second ok one to show the order inside a section.
  const mixed: HostView[] = [
    host({ name: "desktop", channel: "unstable", last_apply: apply({ state: "ok" }) }),
    host({ name: "builder", channel: "stable", last_apply: apply({ state: "ok" }), behind: 3 }),
    host({ name: "router", channel: "stable", online: "off", last_apply: apply({ state: "ok" }) }),
    host({ name: "laptop", last_apply: apply({ state: "running", finished_at: null }) }),
    host({ name: "monitor", online: "agent_unreachable", last_apply: apply({ state: "ok" }) }),
    host({ name: "nas", last_apply: apply({ state: "failed", exit_code: 1 }) }),
  ];
  const show = (hosts = mixed, mode: GroupMode = "status") =>
    render(withActions(fakeActions(), <HostTable hosts={hosts} now={NOW} promote={null} mode={mode} />));

  /** A layout's section headings in DOM order: the table's row headers, the cards' own. */
  const headings = (scope: Element) =>
    [...scope.querySelectorAll("[data-group] > th, [data-group] > h3")].map((h) => h.textContent);

  it("heads each section with its name and count, what needs attention first", () => {
    const { container } = show();
    for (const scope of [container.querySelector("table")!, container.querySelector("[data-layout=cards]")!])
      expect(headings(scope)).toEqual(["Needs attention · 2", "Updating · 1", "Off · 1", "OK · 2"]);
  });

  it("puts the same machines in the same order in both layouts, by channel then name inside a section", () => {
    const { container } = show();
    const order = [
      "monitor", // agent not answering
      "nas", // apply failed
      "laptop", // applying
      "router", // off
      "builder", // applied, stable, behind its channel
      "desktop", // applied, unstable
    ];
    expect([...container.querySelectorAll("table tbody tr[data-host]")].map((r) => r.getAttribute("data-host"))).toEqual(
      order,
    );
    expect([...container.querySelectorAll("[data-layout=cards] li")].map((c) => c.getAttribute("data-host"))).toEqual(
      order,
    );
  });

  it("draws no heading for a section with no machines", () => {
    const { container } = show([host({ name: "desktop", last_apply: apply({ state: "ok" }) })]);
    for (const scope of [container.querySelector("table")!, container.querySelector("[data-layout=cards]")!])
      expect(headings(scope)).toEqual(["OK · 1"]);
  });

  it("colours a section's heading with the state it holds, and spans the whole table", () => {
    const { container } = show();
    const attention = container.querySelector("table [data-group=attention] th")!;
    expect(attention.getAttribute("colspan")).toBe("4");
    expect(attention.getAttribute("scope")).toBe("colgroup");
    expect(attention.querySelector("span")!.className).toContain("text-bad");
    expect(container.querySelector("table [data-group=ok] span")!.className).toContain("text-ok");
    expect(container.querySelector("table [data-group=updating] span")!.className).toContain("text-info");
    expect(container.querySelector("table [data-group=off] span")!.className).toContain("text-muted");
  });
});

describe("Machines type sections", () => {
  // A mixed fleet: servers, workstations, and a machine that does not say what it is.
  const fleet: HostView[] = [
    host({ name: "desktop", role: "workstation", channel: "unstable" }),
    host({ name: "nas", role: "server", channel: "stable" }),
    host({ name: "builder", role: null, channel: "stable" }),
    host({ name: "laptop", role: "workstation", channel: "stable" }),
  ];
  const show = (hosts = fleet) =>
    render(withActions(fakeActions(), <HostTable hosts={hosts} now={NOW} promote={null} mode="type" />));

  const headings = (scope: Element) =>
    [...scope.querySelectorAll("[data-group] > th, [data-group] > h3")].map((h) => h.textContent);

  /** The role chip of a machine's table row, which carries the glyph for what it is. */
  /** The role glyph (the kind cluster's first icon) for a named machine's row. */
  const roleGlyph = (container: Element, name: string) =>
    container.querySelector(`table tr[data-host=${name}] span[role=img] svg`)!;

  it("heads each section with what the machines are and the count, servers first", () => {
    const { container } = show();
    for (const scope of [container.querySelector("table")!, container.querySelector("[data-layout=cards]")!])
      expect(headings(scope)).toEqual(["Servers · 2", "Workstations · 2"]);
  });

  it("puts the same machines in the same order in both layouts, by channel then name inside a section", () => {
    const { container } = show();
    // `builder` says nothing about what it is, so it reads as a server.
    const order = ["builder", "nas", "laptop", "desktop"];
    expect([...container.querySelectorAll("table tbody tr[data-host]")].map((r) => r.getAttribute("data-host"))).toEqual(
      order,
    );
    expect([...container.querySelectorAll("[data-layout=cards] li")].map((c) => c.getAttribute("data-host"))).toEqual(
      order,
    );
  });

  it("gives a machine the section its own role glyph stands for, unset role included", () => {
    const { container } = show();
    const server = svgIconOf(roleGlyph(container, "nas"));
    expect(svgIconOf(roleGlyph(container, "builder"))).toBe(server);
    expect(svgIconOf(roleGlyph(container, "desktop"))).not.toBe(server);
  });

  it("draws no heading for a section with no machines", () => {
    const { container } = show([host({ name: "nas", role: "server" })]);
    for (const scope of [container.querySelector("table")!, container.querySelector("[data-layout=cards]")!])
      expect(headings(scope)).toEqual(["Servers · 1"]);
  });

  it("keeps both headings quiet: what a machine is says nothing about its state", () => {
    const { container } = show();
    const server = container.querySelector("table [data-group=server] th")!;
    expect(server.getAttribute("colspan")).toBe("4");
    expect(server.querySelector("span")!.className).toContain("text-muted");
    expect(container.querySelector("table [data-group=workstation] span")!.className).toContain("text-muted");
  });
});

describe("the Machines grouping toggle", () => {
  const snap = (): Snapshot => ({
    hosts: [
      host({ name: "desktop", role: "workstation", last_apply: apply({ state: "ok" }) }),
      host({ name: "nas", role: "server", channel: "stable", last_apply: apply({ state: "ok" }) }),
    ],
    channels: [{ name: "unstable", head: REV, head_subject: "a commit", build: null }],
    repos: [],
    promote_candidate: null,
    promote: null,
    viewer: "alice@example.com",
    demo: false,
    services: [],
  });
  const show = () => render(withActions(fakeActions(), <DashboardPage />, { snapshot: snap() }));

  /** The Machines section's headings: the sections of whichever grouping is on. */
  const sections = (container: Element) =>
    [...container.querySelectorAll("table [data-group] > th")].map((h) => h.textContent);

  afterEach(() => localStorage.clear());

  it("sits in the Machines heading row, beside the title", () => {
    const { container } = show();
    const toggle = screen.getByRole("group", { name: "Group machines by" });
    const heading = [...container.querySelectorAll("h2")].find((h) => h.textContent === "Machines")!;
    expect(toggle.closest("section")).toBe(heading.closest("section"));
    expect(toggle.parentElement!.contains(heading)).toBe(true);
  });

  it("switches the sections, marks the mode that is on, and remembers the pick", () => {
    const { container } = show();
    const status = screen.getByRole("button", { name: "Status" });
    const type = screen.getByRole("button", { name: "Type" });
    expect(sections(container)).toEqual(["OK · 2"]);
    expect(status.getAttribute("aria-pressed")).toBe("true");
    expect(type.getAttribute("aria-pressed")).toBe("false");

    fireEvent.click(type);
    expect(sections(container)).toEqual(["Servers · 1", "Workstations · 1"]);
    expect(type.getAttribute("aria-pressed")).toBe("true");
    expect(status.getAttribute("aria-pressed")).toBe("false");
    expect(localStorage.getItem(GROUP_KEY)).toBe("type");

    // Back to the grouping the table always had: the default is not worth storing.
    fireEvent.click(status);
    expect(sections(container)).toEqual(["OK · 2"]);
    expect(localStorage.getItem(GROUP_KEY)).toBeNull();
  });

  it("starts in the stored grouping", () => {
    localStorage.setItem(GROUP_KEY, "type");
    const { container } = show();
    expect(sections(container)).toEqual(["Servers · 1", "Workstations · 1"]);
    expect(screen.getByRole("button", { name: "Type" }).getAttribute("aria-pressed")).toBe("true");
  });
});
