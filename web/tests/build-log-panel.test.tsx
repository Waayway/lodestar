// @vitest-environment jsdom
// The live log panel: filter, errors-only, pause/resume, copy/download, line numbers and
// visually distinct markers, all driven by pushed `BuildLogChunk`s (the WebSocket path; the
// REST catch-up fetch is stubbed to never resolve, so these tests are not racing it).
import { act, cleanup, fireEvent, render, screen } from "@testing-library/preact";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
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
    expect(lines[0].className).toContain("text-accent");
    expect(lines[2].className).toContain("text-muted");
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
