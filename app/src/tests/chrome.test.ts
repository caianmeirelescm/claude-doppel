import { describe, expect, it, vi } from "vitest";

import {
  INACTIVE_CLASS,
  VIBRANCY_CLASS,
  initWindowChrome,
  setVibrancy,
  setWindowFocused,
} from "../lib/chrome";

const root = () => document.documentElement;

describe("window chrome classes", () => {
  it("toggles the vibrancy class", () => {
    setVibrancy(true);
    expect(root()).toHaveClass(VIBRANCY_CLASS);
    setVibrancy(false);
    expect(root()).not.toHaveClass(VIBRANCY_CLASS);
  });

  it("marks the window inactive when it loses focus and active when it gets it back", () => {
    setWindowFocused(false);
    expect(root()).toHaveClass(INACTIVE_CLASS);
    setWindowFocused(true);
    expect(root()).not.toHaveClass(INACTIVE_CLASS);
  });

  it("follows the window focus events and stops after dispose", async () => {
    const stop = initWindowChrome();
    await new Promise((resolve) => setTimeout(resolve, 0));
    window.dispatchEvent(new Event("blur"));
    expect(root()).toHaveClass(INACTIVE_CLASS);
    window.dispatchEvent(new Event("focus"));
    expect(root()).not.toHaveClass(INACTIVE_CLASS);

    stop();
    window.dispatchEvent(new Event("blur"));
    expect(root()).not.toHaveClass(INACTIVE_CLASS);
  });

  it("never enables vibrancy in a browser (no Tauri)", async () => {
    const stop = initWindowChrome();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(root()).not.toHaveClass(VIBRANCY_CLASS);
    stop();
  });
});

describe("window drag region", () => {
  it("lets the empty toolbar area drag the window", async () => {
    const { renderApp, instancesScreen } = await import("./helpers");
    renderApp();
    const title = await instancesScreen();
    const toolbar = title.closest("header.toolbar");
    expect(toolbar).toHaveAttribute("data-tauri-drag-region");
    expect(toolbar?.querySelector(".tools")).toHaveAttribute(
      "data-tauri-drag-region",
    );
  });
});

describe("running state refresh", () => {
  it("drops the Running badge once the app was quit outside Doppel", async () => {
    const { mock } = await import("../lib/mock");
    const { renderApp, card } = await import("./helpers");
    const { within } = await import("@testing-library/svelte");
    mock.reset();
    renderApp();
    const work = await card("Work");
    expect(within(work).getByText("Running")).toBeInTheDocument();

    mock.setRunning("Work", false);
    window.dispatchEvent(new Event("focus"));

    await vi.waitFor(() =>
      expect(within(work).queryByText("Running")).not.toBeInTheDocument(),
    );
  });
});
