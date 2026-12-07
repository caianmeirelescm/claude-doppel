import { screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";

import { mock } from "../lib/mock";
import { deferred, instancesScreen, renderApp } from "./helpers";

afterEach(() => {
  vi.restoreAllMocks();
});

const calls = (command: string) =>
  mock.calls.filter((c) => c.command === command);

/**
 * Waits until the check made at start has answered, not just started. The mock answers on a zero-delay timer, so a
 * later timer runs after it and everything it set off.
 */
async function startCheckDone() {
  await waitFor(() => expect(calls("check_for_update")).toHaveLength(1));
  await new Promise((resolve) => setTimeout(resolve, 0));
}

/** The "Doppel for Claude" section of Settings, once Settings is open. */
async function updatesSection() {
  const heading = await screen.findByRole("heading", {
    name: "Doppel for Claude",
    level: 2,
  });
  return within(heading.closest("section") as HTMLElement);
}

/** Opens Settings and returns its "Doppel for Claude" section. */
async function openUpdates(user: ReturnType<typeof renderApp>["user"]) {
  await instancesScreen();
  await user.click(screen.getByRole("button", { name: /^Settings/ }));
  return updatesSection();
}

describe("updates of Doppel itself", () => {
  it("are looked for when the app opens, and an up-to-date app says so", async () => {
    const { user } = renderApp();
    const updates = await openUpdates(user);

    expect(
      await updates.findByText("Up to date (version 0.1.0)."),
    ).toBeInTheDocument();
    expect(calls("check_for_update")).toHaveLength(1);
    expect(
      screen.queryByText("New version of Doppel available"),
    ).not.toBeInTheDocument();
    expect(
      updates.queryByRole("button", { name: /Update to/ }),
    ).not.toBeInTheDocument();
  });

  it("marks Settings and announces a newer version once", async () => {
    mock.reset("update");
    renderApp();
    await instancesScreen();

    const settings = screen.getByRole("button", { name: /^Settings/ });
    expect(
      await within(settings).findByText("New version of Doppel available"),
    ).toBeInTheDocument();
    expect(
      await screen.findByText(
        "Doppel for Claude 0.2.0 is available. Update it in Settings.",
      ),
    ).toBeInTheDocument();
  });

  it("is mentioned in About, which leads to Settings", async () => {
    mock.reset("update");
    const { user } = renderApp();
    await instancesScreen();
    await user.click(screen.getByRole("button", { name: /^About/ }));

    expect(
      await screen.findByText(/Version 0\.2\.0 is available\./),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /Update to/ }),
    ).not.toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: "Update in Settings" }),
    );
    const updates = await updatesSection();
    expect(
      updates.getByRole("button", { name: "Update to 0.2.0" }),
    ).toBeInTheDocument();
  });

  it("says nothing about updates in About when there is none", async () => {
    const { user } = renderApp();
    await instancesScreen();
    await waitFor(() => expect(calls("check_for_update")).toHaveLength(1));
    await user.click(screen.getByRole("button", { name: /^About/ }));
    await screen.findByRole("heading", { name: "Unofficial tool" });
    expect(screen.queryByText(/is available/)).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Update in Settings" }),
    ).not.toBeInTheDocument();
  });

  it("opens Settings and checks again from the app menu", async () => {
    mock.reset("update");
    renderApp();
    await instancesScreen();
    await startCheckDone();

    mock.emit("menu-check-for-updates", null);
    const updates = await updatesSection();
    await waitFor(() => expect(calls("check_for_update")).toHaveLength(2));
    expect(
      await updates.findByRole("button", { name: "Update to 0.2.0" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^Settings/ })).toHaveAttribute(
      "aria-current",
      "page",
    );
  });

  it("shows an error when the check from the app menu fails", async () => {
    renderApp();
    await instancesScreen();
    await startCheckDone();

    mock.control.failCheck = {
      code: "failed",
      message: "Cannot look up the latest release: GitHub cannot be reached.",
    };
    mock.emit("menu-check-for-updates", null);
    const updates = await updatesSection();
    expect(await updates.findByRole("alert")).toHaveTextContent(
      "GitHub cannot be reached",
    );
  });

  it("downloads, checks and installs the update, then restarts", async () => {
    mock.reset("update");
    const hold = deferred();
    mock.control.holdUpdate = hold.promise;
    const { user } = renderApp();
    const updates = await openUpdates(user);

    expect(
      await updates.findByText("Version 0.2.0 is available. You have 0.1.0."),
    ).toBeInTheDocument();
    expect(updates.getByText(/Your instances are not touched/)).toBeVisible();
    await user.click(updates.getByRole("button", { name: "Update to 0.2.0" }));

    expect(
      await updates.findByText("Downloading the update…"),
    ).toBeInTheDocument();
    expect(
      updates.getByRole("button", { name: "Update to 0.2.0" }),
    ).toBeDisabled();
    expect(
      updates.getByRole("button", { name: "Check for updates" }),
    ).toBeDisabled();
    expect(mock.control.restarted).toBe(false);

    hold.release();
    expect(
      await updates.findByText("Opening the new version…"),
    ).toBeInTheDocument();
    expect(mock.control.restarted).toBe(true);
    expect(calls("install_update")).toHaveLength(1);
  });

  it("shows why an update failed and lets the user try again", async () => {
    mock.reset("update");
    mock.control.failUpdate = {
      code: "failed",
      message:
        "The checksum of Doppel-for-Claude_0.2.0_aarch64.app.zip does not match SHA256SUMS.txt.",
    };
    const { user } = renderApp();
    const updates = await openUpdates(user);

    await user.click(
      await updates.findByRole("button", { name: "Update to 0.2.0" }),
    );
    expect(await updates.findByRole("alert")).toHaveTextContent(
      /does not match SHA256SUMS\.txt/,
    );
    expect(mock.control.restarted).toBe(false);
    const retry = updates.getByRole("button", { name: "Update to 0.2.0" });
    expect(retry).toBeEnabled();

    await user.click(retry);
    expect(
      await updates.findByText("Opening the new version…"),
    ).toBeInTheDocument();
    expect(updates.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("sends a copy that cannot replace itself to the release page", async () => {
    mock.reset("update-manual");
    const open = vi.spyOn(window, "open").mockReturnValue(null);
    const { user } = renderApp();
    const updates = await openUpdates(user);

    expect(
      await updates.findByText(/This copy of Doppel is a development build/),
    ).toBeInTheDocument();
    expect(
      updates.queryByRole("button", { name: /Update to/ }),
    ).not.toBeInTheDocument();
    await user.click(
      updates.getByRole("button", { name: "Open the release page" }),
    );
    expect(open).toHaveBeenCalledWith(
      "https://github.com/caianmeirelescm/claude-doppel/releases/tag/v0.2.0",
      "_blank",
      "noopener",
    );
    expect(calls("install_update")).toHaveLength(0);
  });

  it("stays quiet when the check at start fails, but not when asked", async () => {
    mock.control.failCheck = {
      code: "failed",
      message: "Cannot look up the latest release: GitHub cannot be reached.",
    };
    const { user } = renderApp();
    const updates = await openUpdates(user);
    await waitFor(() => expect(calls("check_for_update")).toHaveLength(1));
    expect(updates.queryByRole("alert")).not.toBeInTheDocument();

    mock.control.failCheck = {
      code: "failed",
      message: "Cannot look up the latest release: GitHub cannot be reached.",
    };
    await user.click(
      updates.getByRole("button", { name: "Check for updates" }),
    );
    expect(await updates.findByRole("alert")).toHaveTextContent(
      "GitHub cannot be reached",
    );

    // The next check works and clears the error.
    await user.click(
      updates.getByRole("button", { name: "Check for updates" }),
    );
    expect(await updates.findByText(/Up to date/)).toBeInTheDocument();
    expect(updates.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("does not look at start when the setting is off, and the switch changes it", async () => {
    await mock.invoke("set_setting", {
      key: "check-app-updates",
      value: "off",
    });
    mock.calls.length = 0;
    const { user } = renderApp();
    const updates = await openUpdates(user);
    expect(calls("check_for_update")).toHaveLength(0);

    const toggle = updates.getByRole("switch", {
      name: "Check for updates when Doppel opens",
    });
    expect(toggle).toHaveAttribute("aria-checked", "false");
    await user.click(toggle);
    await waitFor(() => expect(toggle).toHaveAttribute("aria-checked", "true"));
    expect(calls("set_setting").map((c) => c.args)).toContainEqual({
      key: "check-app-updates",
      value: "on",
    });
  });

  it("can be installed from the welcome screen when Claude is missing", async () => {
    mock.reset("claude-missing");
    mock.control.update = {
      ...mock.control.update,
      latest_version: "0.2.0",
      available: true,
      release_url:
        "https://github.com/caianmeirelescm/claude-doppel/releases/tag/v0.2.0",
    };
    const { user } = renderApp();
    await screen.findByRole("heading", {
      name: "Welcome to Doppel for Claude",
    });

    expect(
      await screen.findByText(
        "Doppel for Claude 0.2.0 is available. Update it below.",
      ),
    ).toBeInTheDocument();
    const updates = await updatesSection();
    await user.click(
      await updates.findByRole("button", { name: "Update to 0.2.0" }),
    );
    expect(
      await updates.findByText("Opening the new version…"),
    ).toBeInTheDocument();
    expect(mock.control.restarted).toBe(true);
  });

  it("answers the app menu on the welcome screen too", async () => {
    mock.reset("claude-missing");
    renderApp();
    await screen.findByRole("heading", {
      name: "Welcome to Doppel for Claude",
    });
    await startCheckDone();
    // Nothing new: the welcome screen stays as it was.
    expect(
      screen.queryByRole("heading", { name: "Doppel for Claude", level: 2 }),
    ).not.toBeInTheDocument();

    mock.emit("menu-check-for-updates", null);
    const updates = await updatesSection();
    expect(
      await updates.findByText("Up to date (version 0.1.0)."),
    ).toBeInTheDocument();
    expect(calls("check_for_update")).toHaveLength(2);
    expect(
      screen.getByRole("heading", { name: "Welcome to Doppel for Claude" }),
    ).toBeInTheDocument();
  });

  it("shows the result of the check at start when one was asked meanwhile", async () => {
    mock.reset("claude-missing");
    const hold = deferred();
    mock.control.holdCheck = hold.promise;
    renderApp();
    await screen.findByRole("heading", {
      name: "Welcome to Doppel for Claude",
    });
    await waitFor(() => expect(calls("check_for_update")).toHaveLength(1));

    mock.emit("menu-check-for-updates", null);
    const updates = await updatesSection();
    hold.release();
    expect(
      await updates.findByText("Up to date (version 0.1.0)."),
    ).toBeInTheDocument();
    // It joined the running check instead of starting another.
    expect(calls("check_for_update")).toHaveLength(1);
  });

  it("shows why the check at start failed when one was asked meanwhile", async () => {
    mock.reset("claude-missing");
    const hold = deferred();
    mock.control.holdCheck = hold.promise;
    mock.control.failCheck = {
      code: "failed",
      message: "Cannot look up the latest release: GitHub cannot be reached.",
    };
    renderApp();
    await waitFor(() => expect(calls("check_for_update")).toHaveLength(1));

    mock.emit("menu-check-for-updates", null);
    const updates = await updatesSection();
    hold.release();
    expect(await updates.findByRole("alert")).toHaveTextContent(
      "GitHub cannot be reached",
    );
  });

  it("can be checked from the Windows welcome screen with checks at start off", async () => {
    mock.reset("claude-missing", true);
    await mock.invoke("set_setting", {
      key: "check-app-updates",
      value: "off",
    });
    mock.calls.length = 0;
    const { user } = renderApp();
    await screen.findByRole("heading", {
      name: "Welcome to Doppel for Claude",
    });
    expect(calls("check_for_update")).toHaveLength(0);

    await user.click(
      screen.getByRole("button", { name: "Check for Doppel updates" }),
    );
    const updates = await updatesSection();
    expect(
      await updates.findByText("Up to date (version 0.1.0)."),
    ).toBeInTheDocument();
    // The section has its own button now.
    expect(
      screen.queryByRole("button", { name: "Check for Doppel updates" }),
    ).not.toBeInTheDocument();
  });

  it("works the same on Windows", async () => {
    mock.reset("update", true);
    const { user } = renderApp();
    const updates = await openUpdates(user);

    await user.click(
      await updates.findByRole("button", { name: "Update to 0.2.0" }),
    );
    expect(
      await updates.findByText("Opening the new version…"),
    ).toBeInTheDocument();
    expect(mock.control.restarted).toBe(true);
  });
});
