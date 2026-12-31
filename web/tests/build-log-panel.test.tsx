// @vitest-environment jsdom
// The live log panel: filter, errors-only, pause/resume, copy/download, line numbers and
// visually distinct markers, all driven by pushed `BuildLogChunk`s (the WebSocket path; the
// REST catch-up fetch is stubbed to never resolve, so these tests are not racing it).
import { act, cleanup, fireEvent, render, screen } from "@testing-library/preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { contrastOf } from "./contrast";
import type { BuildLogChunk } from "@/bindings/BuildLogChunk";
import { BuildLogPanel } from "@/components/builds/BuildLogPanel";
import { fakeActions, fakeBuildStream, REV, withActions } from "./helpers";

afterEach(cleanup);

const enc = new TextEncoder();
const chunk = (text: string, offset = 0): BuildLogChunk => ({
  commit: REV,
  offset,
  data: text,
  next: offset + enc.encode(text).length,
  eof: true,
});

function show(stream = fakeBuildStream()) {
  const r = render(withActions(fakeActions(), <BuildLogPanel commit={REV} />, {}, stream));
  return { ...r, stream };
}

async function push(stream: ReturnType<typeof fakeBuildStream>, text: string) {
  await act(async () => {
    stream.pushLog(chunk(text));
  });
}

beforeEach(() => {
  vi.unstubAllGlobals();
  // Never resolves: every test drives the panel through the WebSocket push only.
  vi.stubGlobal("fetch", vi.fn(() => new Promise(() => {})));
});

describe("BuildLogPanel", () => {
  it("shows a loading note before anything has arrived", () => {
    show();
    expect(screen.getByText("Loading log")).toBeTruthy();
  });

  it("numbers every line and tells a phase marker and the truncation marker from ordinary output", async () => {
    const { container, stream } = show();
    await push(
      stream,
      ["── build run: channel=stable attempt=1", "building a", "… 10 bytes omitted …", "copying b"].join("\n"),
    );
    const lines = [...container.querySelectorAll("[data-log-line]")];
    expect(lines.map((l) => l.getAttribute("data-log-line-kind"))).toEqual([
      "marker",
      "output",
      "truncation",
      "output",
    ]);
    expect(lines.map((l) => l.querySelector("span")?.textContent)).toEqual(["1", "2", "3", "4"]);
    expect(lines[0].className).toContain("text-log-phase");
    expect(lines[2].className).toContain("text-log-ink-dim");
  });

  it("filters by substring and by errors-only, but never hides a marker line", async () => {
    const { stream } = show();
    await push(stream, ["── build 2 hosts", "building a", "error: a failed", "copying b"].join("\n"));
    fireEvent.input(screen.getByLabelText("Filter the log"), { target: { value: "copying" } });
    expect(screen.getByText("── build 2 hosts")).toBeTruthy();
    expect(screen.getByText("copying b")).toBeTruthy();
    expect(screen.queryByText("building a")).toBeNull();
    fireEvent.input(screen.getByLabelText("Filter the log"), { target: { value: "" } });
    fireEvent.click(screen.getByRole("button", { name: "Errors only" }));
    expect(screen.getByText("── build 2 hosts")).toBeTruthy();
    expect(screen.getByText("error: a failed")).toBeTruthy();
    expect(screen.queryByText("building a")).toBeNull();
  });

  it("freezes the view on Pause and catches up on Resume", async () => {
    const { stream } = show();
    await push(stream, "first line");
    fireEvent.click(screen.getByRole("button", { name: "Pause" }));
    await push(stream, "first line\nsecond line");
    expect(screen.queryByText("second line")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Resume" }));
    expect(screen.getByText("second line")).toBeTruthy();
  });

  it("copies the filtered text and downloads the full log", async () => {
    const writeText = vi.fn(async () => {});
    vi.stubGlobal("navigator", { ...navigator, clipboard: { writeText } });
    const createObjectURL = vi.fn(() => "blob:fake");
    const revokeObjectURL = vi.fn();
    vi.stubGlobal("URL", { ...URL, createObjectURL, revokeObjectURL });
    const clicked = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});

    const { stream } = show();
    await push(stream, ["error: a failed", "building a"].join("\n"));
    fireEvent.click(screen.getByRole("button", { name: "Errors only" }));
    fireEvent.click(screen.getByRole("button", { name: "Copy" }));
    await vi.waitFor(() => expect(writeText).toHaveBeenCalledWith("error: a failed"));

    fireEvent.click(screen.getByRole("button", { name: "Download" }));
    expect(createObjectURL).toHaveBeenCalled();
    expect(clicked).toHaveBeenCalled();
    expect(revokeObjectURL).toHaveBeenCalledWith("blob:fake");
  });
});

describe("BuildLogPanel while a build is running", () => {
  /** Answers like the server during a build: `eof` is never true, so the log is followed by
   * WebSocket. Answers `eof` after 20 requests, so a runaway loop still ends the test. */
  function serveRunningLog(initial: string) {
    let file = initial;
    const offsets: number[] = [];
    const held: (() => void)[] = [];
    let holding = false;
    vi.stubGlobal(
      "fetch",
      vi.fn(async (url: string) => {
        const offset = Number(new URL(url, "http://x").searchParams.get("offset"));
        offsets.push(offset);
        if (holding) await new Promise<void>((done) => held.push(done));
        const data = file.slice(offset);
        const body = { commit: REV, offset, data, next: offset + data.length, eof: offsets.length >= 20 };
        return new Response(JSON.stringify(body));
      }),
    );
    return {
      offsets,
      append: (text: string) => (file += text),
      hold: () => (holding = true),
      release: () => {
        holding = false;
        for (const done of held.splice(0)) done();
      },
    };
  }
  const settle = () => act(() => new Promise<void>((done) => setTimeout(done, 30)));
  const push = (stream: ReturnType<typeof fakeBuildStream>, text: string, offset: number) =>
    stream.pushLog({ ...chunk(text, offset), eof: false });

  it("stops asking once it has caught up, and still appends what is pushed", async () => {
    const server = serveRunningLog("first\n");
    const { stream } = show();
    await settle();
    // One request for the log, one that finds nothing new, and no more.
    expect(server.offsets).toEqual([0, 6]);
    await act(async () => push(stream, "second\n", 6));
    expect(screen.getByText("second")).toBeTruthy();
    expect(server.offsets).toEqual([0, 6]);
  });

  it("catches up after a gap with one request at a time", async () => {
    const server = serveRunningLog("first\n");
    const { stream } = show();
    await settle();
    server.offsets.length = 0;
    server.hold();
    server.append("second\nthird\n");
    await act(async () => {
      push(stream, "third\n", 13);
      push(stream, "fourth\n", 19);
    });
    expect(server.offsets).toEqual([6]);
    server.release();
    await settle();
    expect(screen.getByText("third")).toBeTruthy();
    // The held request, its "nothing new", and the one asked for meanwhile.
    expect(server.offsets).toEqual([6, 19, 19]);
  });

  it("catches up after a reconnect, when no later push would show the gap", async () => {
    const server = serveRunningLog("first\n");
    const { stream } = show();
    await settle();
    server.append("last\n");
    await act(async () => stream.resync());
    await settle();
    expect(screen.getByText("last")).toBeTruthy();
  });
});

describe("BuildLogPanel contrast", () => {
  it("keeps every control and line type at 4.5:1 or better", async () => {
    vi.stubGlobal("navigator", { ...navigator, clipboard: { writeText: vi.fn() } });
    const { container, stream } = show();
    await push(stream, ["── build 2 hosts", "building a", "… 10 bytes omitted …"].join("\n"));
    const scroller = container.querySelector(".overflow-auto")!;
    Object.defineProperty(scroller, "scrollHeight", { value: 1000, configurable: true });
    Object.defineProperty(scroller, "clientHeight", { value: 100, configurable: true });
    await act(async () => {
      fireEvent.scroll(scroller);
    });
    expect(screen.getByRole("button", { name: "Jump to latest" })).toBeTruthy();
    const texts = [...container.querySelectorAll("button, input, [data-log-line] > span")];
    expect(texts.length).toBeGreaterThan(10);
    for (const el of texts) expect(contrastOf(el), `${el.textContent || el.tagName}`).toBeGreaterThanOrEqual(4.5);
  });
});

describe("BuildLogPanel over plain HTTP", () => {
  it("offers no Copy without a clipboard, only Download", () => {
    vi.stubGlobal("navigator", {});
    show();
    expect(screen.queryByRole("button", { name: "Copy" })).toBeNull();
    expect(screen.getByRole("button", { name: "Download" })).toBeTruthy();
  });
});
