import { screen, waitFor, within } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";

import { mock } from "../lib/mock";
import { card, inCard, instancesScreen, renderApp } from "./helpers";

const OFFICIAL_WARNING =
  "Your main Claude app will be closed. Sessions running in it (including Claude Code) will stop.";

async function openLogin(
  user: ReturnType<typeof renderApp>["user"],
  name = "Personal",
) {
  await instancesScreen();
  await card(name);
  await user.click(
    (await inCard(name)).getByRole("button", { name: "Sign in" }),
  );
  return screen.findByRole("dialog", { name: `Sign in to ${name}` });
}

describe("sign-in dialog", () => {
  it("lists exactly the apps to quit and warns about the official app", async () => {
    const { user } = renderApp();
    const dialog = within(await openLogin(user));

    const list = await dialog.findByRole("list", {
      name: "These apps will be quit",
    });
    const items = within(list).getAllByRole("listitem");
    expect(
      items.map((li) => li.textContent?.replace(/\s+/g, " ").trim()),
    ).toEqual(["Work", "Claude (official app) Official app"]);
    expect(dialog.getByText(OFFICIAL_WARNING)).toBeInTheDocument();
    // Cancel is the default; nothing was executed yet.
    expect(dialog.getByRole("button", { name: "Cancel" })).toHaveFocus();
    expect(mock.calls.some((c) => c.command === "login_execute")).toBe(false);
  });

  it("does not warn about the official app when it is not running", async () => {
    mock.control.running = ["Work"];
    const { user } = renderApp();
    const dialog = within(await openLogin(user));
    await dialog.findByRole("list", { name: "These apps will be quit" });
    expect(dialog.queryByText(OFFICIAL_WARNING)).not.toBeInTheDocument();
  });

  it("asks nothing to quit when nothing runs", async () => {
    mock.control.running = [];
    const { user } = renderApp();
    const dialog = within(await openLogin(user));

    expect(
      await dialog.findByText(/No other Claude app is open/),
    ).toBeInTheDocument();
    expect(dialog.queryByRole("list")).not.toBeInTheDocument();
    await user.click(dialog.getByRole("button", { name: "Open" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    expect(
      mock.calls.find((c) => c.command === "login_execute")?.args?.confirmed,
    ).toEqual([]);
  });

  it("quits and opens with the confirmed plan", async () => {
    const { user } = renderApp();
    const dialog = within(await openLogin(user));
    await user.click(
      await dialog.findByRole("button", { name: "Quit and open" }),
    );

    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    const call = mock.calls.find((c) => c.command === "login_execute");
    expect(call?.args).toEqual({
      key: "00000000-0000-4000-8000-000000000002",
      confirmed: ["Work", "Claude (official app)"],
    });
  });

  it("cancels with Escape without quitting anything", async () => {
    const { user } = renderApp();
    await openLogin(user);
    await user.keyboard("{Escape}");
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    expect(mock.calls.some((c) => c.command === "login_execute")).toBe(false);
  });

  it("shows the new plan when it changed, and asks again", async () => {
    mock.control.running = ["Work", "Claude (official app)"];
    const { user } = renderApp();
    const dialog = within(await openLogin(user));
    await dialog.findByRole("list", { name: "These apps will be quit" });

    // Something else starts after the plan was shown.
    mock.control.running = ["Work", "Claude (official app)", "Side project"];
    await user.click(dialog.getByRole("button", { name: "Quit and open" }));

    expect(await dialog.findByText(/the list changed/)).toBeInTheDocument();
    const list = dialog.getByRole("list", { name: "These apps will be quit" });
    expect(within(list).getAllByRole("listitem")).toHaveLength(3);
    expect(within(list).getByText("Side project")).toBeInTheDocument();
    expect(dialog.getByText(OFFICIAL_WARNING)).toBeInTheDocument();
    // Nothing was quit: the user has to confirm the new list.
    expect(screen.getByRole("dialog")).toBeInTheDocument();

    await user.click(dialog.getByRole("button", { name: "Quit and open" }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    const executions = mock.calls.filter((c) => c.command === "login_execute");
    expect(executions).toHaveLength(2);
    expect(executions[1].args?.confirmed).toEqual([
      "Work",
      "Claude (official app)",
      "Side project",
    ]);
  });
});
