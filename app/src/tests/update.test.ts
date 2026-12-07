import { screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";

import { mock } from "../lib/mock";
import { deferred, instancesScreen, renderApp } from "./helpers";

afterEach(() => {
  vi.restoreAllMocks();
});

const calls = (command: string) =>
  mock.calls.filter((c) => c.command === command);

/** Opens the About page and returns its "Updates" section. */
async function openUpdates(user: ReturnType<typeof renderApp>["user"]) {
  await instancesScreen();
  await user.click(screen.getByRole("button", { name: /^About/ }));
  const heading = await screen.findByRole("heading", {
    name: "Updates",
    level: 2,
  });
  return within(heading.closest("section") as HTMLElement);
}

describe("updates of Doppel itself", () => {
  it("are looked for when the app opens, and an up-to-date app says so", async () => {
    const { user } = renderApp();
    const updates = await openUpdates(user);

    expect(
      await updates.findByText(
        "Doppel for Claude is up to date (version 0.1.0).",
      ),
    ).toBeInTheDocument();
    expect(calls("check_for_update")).toHaveLength(1);
    expect(
      screen.queryByText("New version of Doppel available"),
    ).not.toBeInTheDocument();
    expect(
      updates.queryByRole("button", { name: /Update to/ }),
    ).not.toBeInTheDocument();
  });

  it("marks About and announces a newer version once", async () => {
    mock.reset("update");
    renderApp();
    await instancesScreen();

    const about = screen.getByRole("button", { name: /^About/ });
    expect(
      await within(about).findByText("New version of Doppel available"),
    ).toBeInTheDocument();
    expect(
      await screen.findByText(
        "Doppel for Claude 0.2.0 is available. Update it from About.",
      ),
    ).toBeInTheDocument();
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
    expect(await updates.findByText(/is up to date/)).toBeInTheDocument();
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
