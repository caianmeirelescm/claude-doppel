import { screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";

import { mock } from "../lib/mock";
import { instancesScreen, renderApp } from "./helpers";

const officialCard = () =>
  screen.findByRole("article", { name: "Claude, official app" });

/** Every command a card could send to change an app. The official one must never trigger any of them. */
const CHANGING = [
  "edit_instance",
  "rebuild_instance",
  "rebuild_outdated",
  "delete_instance",
  "login_plan",
  "login_execute",
  "login_paste",
  "open_instance",
  "quit_instance",
  "preview_icon",
];

afterEach(() => {
  vi.restoreAllMocks();
});

describe("the official Claude app", () => {
  it("comes first in the grid, marked and read-only", async () => {
    renderApp();
    await instancesScreen();
    const official = await officialCard();
    const cards = screen.getAllByRole("article");
    expect(cards[0]).toBe(official);

    const inside = within(official);
    expect(inside.getByRole("heading", { name: "Claude" })).toBeInTheDocument();
    expect(inside.getByText("Official app")).toBeInTheDocument();
    expect(inside.getByText("Claude 1.4.2")).toBeInTheDocument();
    expect(inside.queryByText("Running")).not.toBeInTheDocument();

    // Open, and nothing else.
    const buttons = inside.getAllByRole("button");
    expect(buttons.map((b) => b.textContent?.trim())).toEqual(["Open"]);
    for (const name of [
      /Edit/,
      /Delete/,
      /Rebuild/,
      /Repair/,
      /Update/,
      /Sign in/,
    ])
      expect(inside.queryByRole("button", { name })).not.toBeInTheDocument();
  });

  it("shows the installed app's own icon", async () => {
    renderApp();
    await instancesScreen();
    const official = await officialCard();
    await waitFor(() =>
      expect(official.querySelector("img")).toHaveAttribute(
        "src",
        expect.stringMatching(/^data:image\/png;base64,/),
      ),
    );
    expect(
      mock.calls.filter((c) => c.command === "official_icon"),
    ).toHaveLength(1);
  });

  it("reads its icon again after a failure, once the wait is over", async () => {
    mock.control.failOfficialIcons = 1;
    renderApp();
    await instancesScreen();
    const official = await officialCard();
    const reads = () =>
      mock.calls.filter((c) => c.command === "official_icon").length;
    await waitFor(() => expect(reads()).toBe(1));
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(official.querySelector("img")).toBeNull();

    // Too early: the next refresh does not ask again.
    window.dispatchEvent(new Event("focus"));
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(reads()).toBe(1);

    vi.spyOn(Date, "now").mockReturnValue(Date.now() + 5_000);
    window.dispatchEvent(new Event("focus"));
    await waitFor(() =>
      expect(official.querySelector("img")).toHaveAttribute(
        "src",
        expect.stringMatching(/^data:image\/png;base64,/),
      ),
    );
    expect(reads()).toBe(2);
  });

  it("opens with its own command and nothing else", async () => {
    const { user } = renderApp();
    await instancesScreen();
    const official = await officialCard();
    mock.calls.length = 0;

    await user.click(within(official).getByRole("button", { name: "Open" }));

    await waitFor(() =>
      expect(within(official).getByText("Running")).toBeInTheDocument(),
    );
    const sent = mock.calls.map((c) => c.command);
    expect(sent).toContain("open_official_app");
    expect(sent.filter((c) => CHANGING.includes(c))).toEqual([]);
    expect(
      mock.calls.find((c) => c.command === "open_official_app")?.args,
    ).toEqual({});
  });

  it("offers Quit while it runs, like an instance, and only that", async () => {
    mock.reset("official-running");
    renderApp();
    await instancesScreen();
    const inside = within(await officialCard());
    expect(inside.getByText("Running")).toBeInTheDocument();
    expect(
      inside.getAllByRole("button").map((b) => b.textContent?.trim()),
    ).toEqual(["Quit"]);
  });

  it("quits with its own command and nothing else", async () => {
    mock.reset("official-running");
    const { user } = renderApp();
    await instancesScreen();
    const official = await officialCard();
    mock.calls.length = 0;

    await user.click(within(official).getByRole("button", { name: "Quit" }));

    expect(
      await screen.findByText("Claude was asked to quit."),
    ).toBeInTheDocument();
    await waitFor(() =>
      expect(
        within(official).getByRole("button", { name: "Open" }),
      ).toBeInTheDocument(),
    );
    expect(within(official).queryByText("Running")).not.toBeInTheDocument();
    const sent = mock.calls.map((c) => c.command);
    expect(sent).toContain("quit_official_app");
    expect(sent.filter((c) => CHANGING.includes(c))).toEqual([]);
    expect(
      mock.calls.find((c) => c.command === "quit_official_app")?.args,
    ).toEqual({});
  });

  it("follows a change outside Doppel", async () => {
    renderApp();
    await instancesScreen();
    const official = await officialCard();
    mock.setOfficialRunning(true);
    window.dispatchEvent(new Event("focus"));
    await waitFor(() =>
      expect(within(official).getByText("Running")).toBeInTheDocument(),
    );
  });

  it("does not count toward the instance limit", async () => {
    mock.reset("limit");
    renderApp();
    await instancesScreen();
    await officialCard();
    expect(screen.getByText("3/3")).toBeInTheDocument();
  });

  it("greets a new user next to the empty state", async () => {
    mock.reset("empty");
    renderApp();
    await officialCard();
    expect(
      screen.getByRole("heading", { name: "No instances yet" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Create your first instance" }),
    ).toBeEnabled();
  });

  it("is not shown when Claude is missing: the welcome screen is", async () => {
    mock.reset("claude-missing");
    renderApp();
    expect(
      await screen.findByRole("button", { name: /Download Claude Desktop/ }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("article", { name: "Claude, official app" }),
    ).not.toBeInTheDocument();
  });

  it("goes away when Claude is uninstalled", async () => {
    renderApp();
    await instancesScreen();
    await officialCard();
    mock.uninstallClaude();
    await waitFor(() =>
      expect(
        screen.queryByRole("article", { name: "Claude, official app" }),
      ).not.toBeInTheDocument(),
    );
    // The instances stay, with the banner.
    expect(
      screen.getByRole("article", { name: "Personal" }),
    ).toBeInTheDocument();
  });

  it("is the same read-only card on Windows", async () => {
    mock.reset("default", true);
    renderApp();
    await instancesScreen();
    const inside = within(await officialCard());
    expect(inside.getByText("Official app")).toBeInTheDocument();
    expect(
      inside.getAllByRole("button").map((b) => b.textContent?.trim()),
    ).toEqual(["Open"]);
  });
});
