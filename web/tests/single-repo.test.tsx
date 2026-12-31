// @vitest-environment jsdom
// Pins today's single-repo rail+inspector (the gate for the several-repos work): the channel
// switch tabs in channel order, exactly one promote button in the rail foot, and the inspector
// defaulting to the promote target's machine table.
import { cleanup, render } from "@testing-library/preact";
import { afterEach, describe, expect, it } from "vitest";
import type { ChannelView } from "@/bindings/ChannelView";
import type { Snapshot } from "@/bindings/Snapshot";
import { DashboardPage } from "@/pages/DashboardPage";
import { fakeActions, host, withActions } from "./helpers";

afterEach(cleanup);

const channel = (name: string, head: string): ChannelView => ({
  name,
  repo: "default",
  head,
  head_subject: `${name} commit`,
  build: null,
});

const snap = (): Snapshot => ({
  hosts: [host({ name: "desktop", channel: "unstable" }), host({ name: "router", channel: "stable" })],
  channels: [
    channel("unstable", "a".repeat(40)),
    channel("stable", "b".repeat(40)),
    channel("testing", "c".repeat(40)),
  ],
  repos: [],
  promote_candidate: "a".repeat(40),
  promote: { from: "unstable", to: "stable" },
  viewer: "alice@example.com",
  demo: false,
  services: [],
});

function show() {
  return render(withActions(fakeActions(), <DashboardPage />, { snapshot: snap() }));
}

describe("the single-repo rail", () => {
  it("switches between the channels in channel order, defaulting to the promote target", () => {
    const { container } = show();
    const tabs = [...container.querySelectorAll('button[data-channel]')];
    expect(tabs.map((t) => t.getAttribute("data-channel"))).toEqual(["unstable", "stable", "testing"]);
    expect(tabs.find((t) => t.getAttribute("data-channel") === "stable")!.getAttribute("aria-pressed")).toBe("true");
    // Only "stable"'s own machine (router) shows in the rail head's mobile apply count context,
    // but the Machines table underneath is repo-wide: both machines are visible.
    expect(container.textContent).toContain("desktop");
    expect(container.textContent).toContain("router");
  });

  it("shows exactly one promote button, in the rail foot", () => {
    const { container } = show();
    const buttons = [...container.querySelectorAll("button")].filter((b) => b.textContent?.startsWith("Promote"));
    expect(buttons).toHaveLength(1);
  });

  it("has no per-repo heading (there is only one repo today), and a Machines section in the inspector", () => {
    const { container } = show();
    const headings = [...container.querySelectorAll("h2")].map((h) => h.textContent);
    expect(headings).toEqual(["stable", "Machines", "Audit"]);
    expect(container.querySelector('[role="group"][aria-label="Repo"]')).toBeNull();
  });
});
