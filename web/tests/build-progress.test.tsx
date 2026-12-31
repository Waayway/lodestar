// @vitest-environment jsdom
// Where a building commit is right now: the phase stepper, the per-host chips, the stuck
// warning, and the small phase+elapsed note on the channel strip's build dot.
import { act, cleanup, render, screen } from "@testing-library/preact";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { BuildProgressView } from "@/bindings/BuildProgressView";
import type { ChannelBuildView } from "@/bindings/ChannelBuildView";
import type { ChannelView } from "@/bindings/ChannelView";
import type { HostProgressView } from "@/bindings/HostProgressView";
import { HostStateChips } from "@/components/builds/HostStateChips";
import { PhaseStepper } from "@/components/builds/PhaseStepper";
import { StuckWarning } from "@/components/builds/StuckWarning";
import { useBuildProgress } from "@/connection/hooks";
import { ChannelStrip } from "@/components/fleet/ChannelStrip";
import { fakeActions, fakeBuildStream, me, NOW, REV, withActions } from "./helpers";

afterEach(cleanup);

const progress = (over: Partial<BuildProgressView> = {}): BuildProgressView => ({
  commit: REV,
  phase: "build",
  started_at: NOW - 40,
  phase_started_at: NOW - 25,
  last_output_at: NOW - 5,
  activity: "building '/nix/store/x.drv'",
  hosts: [
    { name: "a", state: "building" },
    { name: "b", state: "queued" },
  ],
  ...over,
});

describe("PhaseStepper", () => {
  it("marks phases before the current one done, the current one with its elapsed time, and the rest upcoming", () => {
    const { container } = render(<PhaseStepper progress={progress({ phase: "build" })} now={NOW} />);
    const states = [...container.querySelectorAll("[data-phase]")].map((el) => [
      el.getAttribute("data-phase"),
      el.getAttribute("data-phase-state"),
    ]);
    expect(states).toEqual([
      ["evaluate", "done"],
      ["copy", "done"],
      ["build", "current"],
      ["verify", "upcoming"],
      ["publish", "upcoming"],
      ["index", "upcoming"],
    ]);
    const current = container.querySelector('[data-phase="build"]')!;
    expect(current.textContent).toContain("25s");
  });

  it("treats a phase it does not recognise as every step still being upcoming", () => {
    const { container } = render(<PhaseStepper progress={progress({ phase: "future-phase" })} now={NOW} />);
    const states = [...container.querySelectorAll("[data-phase]")].map((el) => el.getAttribute("data-phase-state"));
    expect(states.every((s) => s === "upcoming")).toBe(true);
  });
});

describe("HostStateChips", () => {
  it("renders nothing without hosts", () => {
    const { container } = render(<HostStateChips hosts={[]} />);
    expect(container.firstChild).toBeNull();
  });

  it("shows every host's name and state, spinning while it is active", () => {
    const hosts: HostProgressView[] = [
      { name: "a", state: "building" },
      { name: "b", state: "built" },
      { name: "c", state: "failed" },
      { name: "d", state: "queued" },
    ];
    const { container } = render(<HostStateChips hosts={hosts} />);
    const chip = (name: string) => container.querySelector(`[data-host-chip="${name}"]`)!;
    expect(chip("a").getAttribute("data-host-chip-state")).toBe("building");
    expect(chip("a").querySelector("svg")?.classList.contains("animate-spin")).toBe(true);
    expect(chip("b").querySelector("svg")?.classList.contains("animate-spin")).toBeFalsy();
    expect(chip("c").textContent).toContain("failed");
    expect(chip("d").textContent).toContain("queued");
  });
});

describe("StuckWarning", () => {
  it("says nothing under 2 minutes of silence", () => {
    const { container } = render(<StuckWarning lastOutputAt={NOW - 119} now={NOW} />);
    expect(container.firstChild).toBeNull();
  });

  it("warns once output has been quiet 2 minutes or more", () => {
    render(<StuckWarning lastOutputAt={NOW - 125} now={NOW} />);
    expect(screen.getByText(/No output for 2m/)).toBeTruthy();
  });
});

describe("the channel strip's build indicator", () => {
  const channel = (build: ChannelBuildView | null): ChannelView => ({
    name: "stable",
    head: REV,
    head_subject: "fix(users): linger",
    build,
  });
  const building: ChannelBuildView = { commit: REV, state: "building", failed_hosts: [], finished_at: null };

  it("shows the live phase and elapsed time once the tracker has something to say", async () => {
    const stream = fakeBuildStream();
    render(
      withActions(fakeActions(), <ChannelStrip channels={[channel(building)]} pair={null} candidate={null} now={NOW} />, {
        viewer: me({}),
      }, stream),
    );
    // Before anything is pushed: the dot and its words, but no phase note yet.
    expect(screen.getByText("Building on the builder")).toBeTruthy();
    expect(document.querySelector("[data-build-phase]")).toBeNull();
    await act(async () => {
      stream.pushProgress(progress({ phase: "copy", phase_started_at: NOW - 12 }));
    });
    expect(screen.getByText("copy · 12s")).toBeTruthy();
  });
});

describe("live progress", () => {
  it("is not overwritten by an older answer to the first request", async () => {
    let answer: (response: Response) => void = () => {};
    vi.stubGlobal("fetch", vi.fn(() => new Promise<Response>((resolve) => (answer = resolve))));
    const stream = fakeBuildStream();
    function Probe() {
      return <p>{useBuildProgress(REV)?.phase ?? "none"}</p>;
    }
    render(withActions(fakeActions(), <Probe />, {}, stream));
    await act(async () => stream.pushProgress(progress({ phase: "publish" })));
    await act(async () => {
      answer(Response.json({ enabled: true, builds: [{ commit: REV, progress: progress({ phase: "copy" }) }] }));
      await new Promise((done) => setTimeout(done, 10));
    });
    expect(screen.getByText("publish")).toBeTruthy();
    vi.unstubAllGlobals();
  });
});
