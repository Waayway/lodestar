// @vitest-environment jsdom
// Pins today's single-repo dashboard, the gate for the several-repos work: the channel heads
// in channel order with one promote button between its pair, and no per-repo heading (there is
// only one repo today).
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

/** The channel heads in the strip by `data-channel`, and "promote" for the Promote button
 * between the pair, in the order they are mounted in the DOM. Each head also carries its own
 * quiet "Apply newest" button now, so only buttons named "Promote ..." count as "promote". */
function cardOrder(container: Element): string[] {
  const heading = [...container.querySelectorAll("h2")].find((h) => h.textContent === "Channels")!;
  const section = heading.closest("section")!;
  return [...section.querySelectorAll("[data-channel], button")]
    .filter((el) => el.hasAttribute("data-channel") || el.textContent?.startsWith("Promote"))
    .map((el) => el.getAttribute("data-channel") ?? "promote");
}

describe("the single-repo dashboard", () => {
  it("orders the channel heads with the promote button between its pair", () => {
    const { container } = show();
    expect(cardOrder(container)).toEqual(["unstable", "promote", "stable", "testing"]);
  });

  it("shows exactly one promote button", () => {
    const { container } = show();
    expect(cardOrder(container).filter((name) => name === "promote")).toHaveLength(1);
  });

  it("has no per-repo heading: only Channels, Machines and Audit", () => {
    const { container } = show();
    const headings = [...container.querySelectorAll("h2")].map((h) => h.textContent);
    expect(headings).toEqual(["Channels", "Machines", "Audit"]);
  });
});
