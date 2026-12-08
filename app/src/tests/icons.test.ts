import { waitFor } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";

import { mock } from "../lib/mock";
import { card, renderApp } from "./helpers";

afterEach(() => {
  vi.restoreAllMocks();
});

const previews = () =>
  mock.calls.filter((c) => c.command === "preview_icon").length;

/** The rendered picture of a card's icon, or `null` while it shows the placeholder. */
const picture = (article: HTMLElement) => article.querySelector("img.icon");

describe("instance icons", () => {
  it("are rendered again after a failure, once the wait is over", async () => {
    // A slow first start makes every icon fail once.
    mock.control.failPreviews = 100;
    renderApp();
    const work = await card("Work");
    await waitFor(() => expect(previews()).toBeGreaterThanOrEqual(3));
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(picture(work)).toBeNull();

    // Rendering works again, but the wait is not over: nothing is asked yet.
    mock.control.failPreviews = 0;
    const asked = previews();
    window.dispatchEvent(new Event("focus"));
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(previews()).toBe(asked);
    expect(picture(work)).toBeNull();

    // Later, the next refresh renders the icon.
    const now = Date.now();
    vi.spyOn(Date, "now").mockReturnValue(now + 5_000);
    window.dispatchEvent(new Event("focus"));
    await waitFor(() => expect(picture(work)).not.toBeNull());
    expect(previews()).toBeGreaterThan(asked);
  });

  it("wait longer after each failure", async () => {
    mock.control.failPreviews = 100;
    renderApp();
    await card("Work");
    await waitFor(() => expect(previews()).toBeGreaterThanOrEqual(3));
    await new Promise((resolve) => setTimeout(resolve, 0));
    const start = Date.now();
    const clock = vi.spyOn(Date, "now");

    // The first retry comes after 4 s and fails again.
    clock.mockReturnValue(start + 5_000);
    let asked = previews();
    window.dispatchEvent(new Event("focus"));
    await waitFor(() => expect(previews()).toBeGreaterThan(asked));
    await new Promise((resolve) => setTimeout(resolve, 0));

    // The next one waits 8 s from that failure: 5 s later is too early.
    asked = previews();
    clock.mockReturnValue(start + 10_000);
    window.dispatchEvent(new Event("focus"));
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(previews()).toBe(asked);

    clock.mockReturnValue(start + 14_000);
    window.dispatchEvent(new Event("focus"));
    await waitFor(() => expect(previews()).toBeGreaterThan(asked));
  });
});
