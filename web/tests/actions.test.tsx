// @vitest-environment jsdom
// Actions from the page: the buttons call the right action with the right arguments, and
// are disabled when they can't act.
import { cleanup, fireEvent, render, screen } from "@testing-library/preact";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ChannelView } from "@/bindings/ChannelView";
import type { HostView } from "@/bindings/HostView";
import { ChannelStrip } from "@/components/fleet/ChannelStrip";
import { HostRow } from "@/components/fleet/HostRow";
import { PromoteDialog } from "@/components/fleet/PromoteDialog";
import { apply, fakeActions, host, me, NOW, REV, withActions } from "./helpers";

/** The three viewers: a reader, an admin off the tailnet, an admin who may act. */
const viewers = {
  reader: { viewer: me({ viewer: "alice", role: "reader", can_act: false, reason: "not_admin" }) },
  offTailnet: { viewer: me({ can_act: false, reason: "not_tailnet" }) },
  admin: { viewer: me({}) },
};

function renderRow(h: HostView, actions = fakeActions(), state = viewers.admin) {
  const r = render(
    withActions(
      actions,
      <table>
        <tbody>
          <HostRow host={h} now={NOW} channelRole="unstable" />
        </tbody>
      </table>,
      state,
    ),
  );
  return { ...r, actions };
}

afterEach(cleanup);

describe("HostRow actions", () => {

  it("opens the log of the last apply from an icon button with a label", () => {
    const { actions } = renderRow(host({ last_apply: apply({ apply_id: "a7" }) }));
    fireEvent.click(screen.getByRole("button", { name: "Show log for desktop" }));
    expect(actions.showLog).toHaveBeenCalledWith("desktop", "a7");
  });

  it("has no log button before the first apply", () => {
    renderRow(host({ last_apply: null }));
    expect(screen.queryByRole("button", { name: /Show log/ })).toBeNull();
    expect(screen.getByText("never")).toBeTruthy();
  });

  it("applies newest on click, and not while an apply runs", async () => {
    const { actions } = renderRow(host({ behind: 2 }));
    fireEvent.click(screen.getByRole("button", { name: "Apply newest" }));
    expect(actions.applyHost).toHaveBeenCalledWith("desktop");
    cleanup();
    renderRow(host({ last_apply: apply({ state: "running", finished_at: null }) }));
    const b = screen.getByRole("button", { name: "Applying" }) as HTMLButtonElement;
    expect(b.disabled).toBe(true);
  });

  it("says when an apply is queued for a machine that is off", () => {
    renderRow(host({ online: "off", desired_apply_id: "a9", last_apply: apply({ apply_id: "a1" }) }));
    expect(screen.getByText("Queued: sent when desktop comes online")).toBeTruthy();
  });
});

describe("ChannelStrip", () => {
  const pair = { from: "unstable", to: "stable" };
  const strip = (candidate: string | null, channels: ChannelView[]) =>
    render(withActions(fakeActions(), <ChannelStrip channels={channels} pair={pair} candidate={candidate} now={NOW} />));
  const channels: ChannelView[] = [
    { name: "unstable", head: REV, head_subject: "fix(users): linger", build: null },
    { name: "stable", head: "f".repeat(40), head_subject: "old", build: null },
  ];

  it("sizes to its content and shows each channel's pill and head", () => {
    const { container } = strip(REV, channels);
    const box = container.firstElementChild!;
    expect(box.className).toContain("inline-flex");
    expect(box.className.split(" ")).not.toContain("w-full");
    expect(box.getAttribute("title")).toBe("unstable → stable");
    expect(container.querySelector("[data-channel=unstable] [data-role=unstable]")!.textContent).toBe("unstable");
    expect(container.querySelector("[data-channel=stable] [data-role=stable]")!.textContent).toBe("stable");
    expect(screen.getByText("0123456")).toBeTruthy();
    expect(screen.getByText("fffffff")).toBeTruthy();
  });

  it("shows the Promote button only when there is a candidate", () => {
    strip(REV, channels);
    expect(screen.getByRole("button", { name: "Promote 0123456" })).toBeTruthy();
    cleanup();
    strip(null, channels);
    expect(screen.queryByRole("button", { name: /Promote/ })).toBeNull();
    expect(screen.getByText("nothing to promote")).toBeTruthy();
  });

  it("says so when a channel has no head, and lists channels outside the pair", () => {
    const { container } = strip(null, [...channels, { name: "edge", head: null, head_subject: null, build: null }]);
    const edge = container.querySelector("[data-channel=edge]")!;
    expect(edge.textContent).toContain("no head");
    expect(edge.querySelector("[data-role=other]")!.textContent).toBe("edge");
  });
});

describe("PromoteDialog", () => {
  it("promotes the commit it showed when it opened, even if the candidate moved since", async () => {
    const actions = fakeActions();
    const pair = { from: "unstable", to: "stable" };
    const channels: ChannelView[] = [
      { name: "unstable", head: REV, head_subject: "first", build: null },
      { name: "stable", head: "f".repeat(40), head_subject: "old", build: null },
    ];
    const ui = (candidate: string) =>
      withActions(actions, <PromoteDialog candidate={candidate} pair={pair} channels={channels} />);
    const { rerender } = render(ui(REV));
    fireEvent.click(screen.getByRole("button", { name: "Promote 0123456" }));
    expect(await screen.findByRole("dialog")).toBeTruthy();
    rerender(ui("a".repeat(40)));
    fireEvent.click(screen.getAllByRole("button", { name: "Promote 0123456" }).at(-1)!);
    await vi.waitFor(() => expect(actions.promote).toHaveBeenCalledWith(REV, pair, undefined));
  });
});

describe("action buttons by viewer", () => {
  const channel: ChannelView = { name: "unstable", head: REV, head_subject: "s", build: null };
  const pair = { from: "unstable", to: "stable" };
  const channels: ChannelView[] = [channel, { name: "stable", head: "f".repeat(40), head_subject: "old", build: null }];
  const cases: [string, (a: ReturnType<typeof fakeActions>, v: typeof viewers.admin) => unknown, string, string][] = [
    [
      "HostRow",
      (a, v) => renderRow(host({ behind: 2, last_apply: apply({}) }), a, v),
      "Apply newest",
      "applyHost",
    ],
    [
      "ChannelStrip",
      (a, v) => render(withActions(a, <ChannelStrip channels={channels} pair={pair} candidate={REV} now={NOW} />, v)),
      "Promote 0123456",
      "none",
    ],
    [
      "PromoteDialog",
      (a, v) =>
        render(withActions(a, <PromoteDialog candidate={REV} pair={pair} channels={channels} />, v)),
      "Promote 0123456",
      "none",
    ],
  ];

  for (const [name, show, label, action] of cases) {
    it(`${name}: a reader has no button`, () => {
      show(fakeActions(), viewers.reader);
      expect(screen.queryByRole("button", { name: label })).toBeNull();
    });

    it(`${name}: an admin off the tailnet sees it disabled with the reason and cannot click`, () => {
      const actions = fakeActions();
      show(actions, viewers.offTailnet);
      const b = screen.getByRole("button", { name: label }) as HTMLButtonElement;
      expect(b.disabled).toBe(true);
      expect(b.title).toBe("Only over Tailscale");
      fireEvent.click(b);
      expect(screen.queryByRole("dialog")).toBeNull();
      for (const fn of Object.values(actions)) expect(fn).not.toHaveBeenCalled();
    });

    it(`${name}: an admin who may act has it enabled`, () => {
      const actions = fakeActions();
      show(actions, viewers.admin);
      const b = screen.getByRole("button", { name: label }) as HTMLButtonElement;
      expect(b.disabled).toBe(false);
      expect(b.title).not.toBe("Only over Tailscale");
      fireEvent.click(b);
      if (action !== "none") expect(actions[action as "applyHost"]).toHaveBeenCalled();
    });
  }

  it("a reader still gets the log button", () => {
    const actions = fakeActions();
    renderRow(host({ last_apply: apply({ apply_id: "a7" }) }), actions, viewers.reader);
    fireEvent.click(screen.getByRole("button", { name: "Show log for desktop" }));
    expect(actions.showLog).toHaveBeenCalledWith("desktop", "a7");
  });
});
