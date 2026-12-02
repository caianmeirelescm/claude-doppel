import { screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";

import { mock } from "../lib/mock";
import { card, instancesScreen, renderApp } from "./helpers";

describe("welcome screen", () => {
  it("shows when Claude Desktop is missing and blocks the rest", async () => {
    mock.reset("claude-missing");
    renderApp();

    expect(
      await screen.findByRole("heading", {
        name: "Welcome to Doppel for Claude",
      }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Download Claude Desktop" }),
    ).toBeEnabled();
    expect(
      screen.getByRole("button", { name: "I installed it somewhere else…" }),
    ).toBeEnabled();
    expect(screen.getByRole("button", { name: "Check again" })).toBeEnabled();
    expect(
      screen.queryByRole("button", { name: "New instance" }),
    ).not.toBeInTheDocument();
    expect(screen.queryByRole("navigation")).not.toBeInTheDocument();
  });

  it("opens the download page", async () => {
    mock.reset("claude-missing");
    const { user } = renderApp();
    await user.click(
      await screen.findByRole("button", { name: "Download Claude Desktop" }),
    );
    expect(mock.calls.map((c) => c.command)).toContain("open_download_page");
  });

  it("leaves the screen by itself when base-app-changed reports Claude", async () => {
    mock.reset("claude-missing");
    renderApp();
    await screen.findByRole("heading", {
      name: "Welcome to Doppel for Claude",
    });

    mock.installClaude("1.4.2");

    await instancesScreen();
    expect(
      screen.queryByRole("heading", { name: "Welcome to Doppel for Claude" }),
    ).not.toBeInTheDocument();
    // The instances of the sample store show up after the change.
    expect(await card("Work")).toBeInTheDocument();
  });

  it("says Claude is still missing when checking again finds nothing", async () => {
    mock.reset("claude-missing");
    const { user } = renderApp();
    await user.click(
      await screen.findByRole("button", { name: "Check again" }),
    );
    expect(
      await screen.findByText("Claude Desktop was not found yet."),
    ).toBeInTheDocument();
  });

  it("validates an app picked somewhere else and shows the error inline", async () => {
    mock.reset("claude-missing");
    mock.control.picks["claude-app"] = "/Applications/Notes.app";
    const { user } = renderApp();
    await user.click(
      await screen.findByRole("button", {
        name: "I installed it somewhere else…",
      }),
    );

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("is not Claude Desktop");
    expect(
      screen.getByRole("heading", { name: "Welcome to Doppel for Claude" }),
    ).toBeInTheDocument();
  });

  it("continues after picking a valid Claude app", async () => {
    mock.reset("claude-missing");
    mock.control.picks["claude-app"] = "/Volumes/Tools/Claude.app";
    const { user } = renderApp();
    await user.click(
      await screen.findByRole("button", {
        name: "I installed it somewhere else…",
      }),
    );
    await instancesScreen();
    expect(mock.calls.some((c) => c.command === "pick_base_app")).toBe(true);
  });
});

describe("when Claude disappears later", () => {
  it("shows a banner and disables create and rebuild", async () => {
    renderApp();
    await instancesScreen();
    expect(
      await screen.findByRole("button", { name: "New instance" }),
    ).toBeEnabled();

    mock.uninstallClaude();

    const banner = await screen.findByRole("alert");
    expect(banner).toHaveTextContent("Claude Desktop was not found");
    expect(screen.getByRole("button", { name: "New instance" })).toBeDisabled();
    await waitFor(() =>
      expect(screen.getByRole("button", { name: /Update$/ })).toBeDisabled(),
    );
    // The welcome screen does not come back: the instances stay usable.
    expect(
      screen.queryByRole("heading", { name: "Welcome to Doppel for Claude" }),
    ).not.toBeInTheDocument();
    expect(await card("Work")).toBeInTheDocument();
  });
});
