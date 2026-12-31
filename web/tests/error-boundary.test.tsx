// @vitest-environment jsdom
// A page that throws while rendering says so instead of leaving the dashboard blank.
import { act, cleanup, render, screen } from "@testing-library/preact";
import { afterEach, describe, expect, it } from "vitest";
import { ErrorBoundary } from "@/components/layout/ErrorBoundary";

afterEach(cleanup);

describe("ErrorBoundary", () => {
  it("shows what failed, and draws the page again after a navigation", async () => {
    let broken = true;
    function Page() {
      if (broken) throw new Error("boom");
      return <p>the page</p>;
    }
    render(
      <ErrorBoundary>
        <Page />
      </ErrorBoundary>,
    );
    await act(async () => {});
    expect(screen.getByRole("alert").textContent).toContain("boom");
    broken = false;
    await act(async () => {
      window.dispatchEvent(new Event("hashchange"));
    });
    expect(screen.getByText("the page")).toBeTruthy();
  });
});
