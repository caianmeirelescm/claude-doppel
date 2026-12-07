import { screen, waitFor, within } from "@testing-library/svelte";
import { beforeEach, describe, expect, it } from "vitest";

import { mock } from "../lib/mock";
import { platformOf } from "../lib/platform";
import { macStrings, winStrings } from "../lib/strings";
import { card, inCard, instancesScreen, renderApp } from "./helpers";

describe("platform", () => {
  it("comes from the user agent, or the query in a browser", () => {
    expect(platformOf("Mozilla/5.0 (Windows NT 10.0; Win64; x64)")).toBe(
      "windows",
    );
    expect(platformOf("Mozilla/5.0 (Macintosh)")).toBe("macos");
    expect(platformOf("Mozilla/5.0 (win32) jsdom/26")).toBe("macos");
    expect(platformOf("Macintosh", "?platform=windows&mock=empty")).toBe(
      "windows",
    );
    expect(platformOf("Macintosh", "?platform=beos")).toBe("macos");
  });

  it("changes only what Windows says differently", () => {
    expect(winStrings.card.rebuild).toBe("Repair");
    expect(winStrings.card.open).toBe(macStrings.card.open);
    expect(winStrings.appName).toBe(macStrings.appName);
    expect(winStrings.delete.dataDelete("X")).toContain("Recycle Bin");
    const { lead, needs, waiting } = winStrings.welcome;
    const said = [
      lead,
      needs,
      waiting,
      winStrings.delete.body("X"),
      winStrings.restore.lead,
      winStrings.form.nameHint,
    ].join(" ");
    expect(said).not.toMatch(/Mac|Trash|Dock|Applications/);
  });
});

describe("instances that are shortcuts", () => {
  beforeEach(() => mock.reset("default", true));

  it("offer nothing about signing, updates or imports", async () => {
    const { user } = renderApp();
    await instancesScreen();
    await card("Personal");
    expect(screen.queryByText(/Update all/)).not.toBeInTheDocument();
    expect(
      screen.queryByText(macStrings.card.updateCheckOn),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: macStrings.header.newMenu }),
    ).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Settings" }));
    expect(
      await screen.findByRole("heading", { name: "Claude Desktop" }),
    ).toBeInTheDocument();
    for (const heading of ["Signing", "Maintenance"])
      expect(
        screen.queryByRole("heading", { name: heading }),
      ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Change…" }),
    ).not.toBeInTheDocument();
    // The only switch is the one about updates of Doppel itself, not of instances.
    expect(screen.getAllByRole("switch")).toHaveLength(1);
    expect(
      screen.getByRole("switch", {
        name: "Check for updates when Doppel opens",
      }),
    ).toBeInTheDocument();
  });

  it("are not held back by a missing certificate", async () => {
    mock.reset("no-signing", true);
    renderApp();
    await instancesScreen();
    await card("Work");
    expect(screen.getByRole("button", { name: "New instance" })).toBeEnabled();
  });

  it("bring the menu back when there is something to restore", async () => {
    mock.addKept("Old");
    const { user } = renderApp();
    await instancesScreen();
    await user.click(
      await screen.findByRole("button", { name: macStrings.header.newMenu }),
    );
    const items = screen.getAllByRole("menuitem");
    expect(items).toHaveLength(1);
    expect(items[0]).toHaveTextContent("Restore");
  });

  it("refuse names that are not file names", async () => {
    await expect(
      mock.invoke("create_instance", { req: { name: "CON" } }),
    ).rejects.toMatchObject({ code: "invalid" });
  });
});

describe("sign-in with a pasted link", () => {
  beforeEach(() => mock.reset("default", true));

  async function openLogin() {
    const view = renderApp();
    await instancesScreen();
    await view.user.click(
      (await inCard("Personal")).getByRole("button", { name: "Sign in" }),
    );
    const dialog = within(
      await screen.findByRole("dialog", { name: "Sign in to Personal" }),
    );
    const field = await dialog.findByLabelText("Sign-in link");
    return { ...view, dialog, field };
  }

  it("opens the instance and stays there for the link", async () => {
    const { user, dialog, field } = await openLogin();
    expect(dialog.queryByRole("list")).not.toBeInTheDocument();
    await user.click(dialog.getByRole("button", { name: "Open" }));
    await waitFor(() => expect(field).toBeEnabled());
    expect(mock.calls.some((c) => c.command === "login_execute")).toBe(true);

    await user.type(field, "claude://login?code=SECRET");
    await user.click(dialog.getByRole("button", { name: "Use link" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    expect(mock.calls.some((c) => c.command === "login_paste")).toBe(true);
    expect(document.body.textContent).not.toContain("SECRET");
  });

  it("hides the link and refuses anything else", async () => {
    const { user, dialog, field } = await openLogin();
    expect(field).toHaveAttribute("type", "password");
    await user.type(field, "https://claude.ai/SECRET");
    await user.click(dialog.getByRole("button", { name: "Use link" }));
    const error = await dialog.findByRole("alert");
    expect(error).toHaveTextContent("starts with claude://");
    expect(error).not.toHaveTextContent("SECRET");
    expect(field).toHaveValue("");
    expect(mock.calls.some((c) => c.command === "login_paste")).toBe(false);
  });
});
