// @vitest-environment jsdom
// The build of a channel's head on the builder, as the channel strip shows it: a pulsing dot
// while the builder works, and nothing once it is done. How a finished build went (and Retry
// build) is the Builds tab's job; see builds-page.test.tsx.
import { cleanup, render } from "@testing-library/preact";
import { afterEach, describe, expect, it } from "vitest";
import type { ChannelBuildView } from "@/bindings/ChannelBuildView";
import type { ChannelView } from "@/bindings/ChannelView";
import { ChannelStrip } from "@/components/fleet/ChannelStrip";
import { fakeActions, me, NOW, REV, withActions } from "./helpers";

const channel = (build: ChannelBuildView | null): ChannelView => ({
  name: "stable",
  head: REV,
  head_subject: "fix(users): linger",
  build,
});
const state = (over: Partial<ChannelBuildView>): ChannelBuildView => ({
  commit: REV,
  state: "ok",
  failed_hosts: [],
  finished_at: 1n,
  ...over,
});

function show(build: ChannelBuildView | null) {
  return render(
    withActions(
      fakeActions(),
      <ChannelStrip channels={[channel(build)]} pair={null} candidate={null} now={NOW} />,
      { viewer: me({}) },
    ),
  );
}

afterEach(cleanup);

describe("build state on the channel strip", () => {
  it("shows nothing without a build", () => {
    const { container } = show(null);
    expect(container.querySelector("[data-build]")).toBeNull();
  });

  it("marks a building head with a pulsing dot, and says so in words too", () => {
    const { container } = show(state({ state: "building", finished_at: null }));
    const dot = container.querySelector("[data-channel=stable] [data-build=building]")!;
    expect(dot.className).toContain("animate-pulse");
    expect(dot.className).toContain("bg-info");
    // The dot is colour alone, so the state is also there for a screen reader.
    expect(container.querySelector("[data-channel=stable] .sr-only")!.textContent).toBe(
      "Building on the builder",
    );
  });

  it("drops the dot once the build finished, however it went", () => {
    for (const s of [state({}), state({ state: "failed", failed_hosts: ["prod"] })]) {
      const { container } = show(s);
      expect(container.querySelector("[data-build]")).toBeNull();
      cleanup();
    }
  });
});
