import { screen, waitFor, within } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";

import { mock } from "../lib/mock";
import { instancesScreen, renderApp } from "./helpers";

/** Opens the Settings page and returns the terminal command section. */
async function openCli(user: ReturnType<typeof renderApp>["user"]) {
  await instancesScreen();
  await user.click(screen.getByRole("button", { name: "Settings" }));
  const heading = await screen.findByRole("heading", {
    name: "Terminal command",
    level: 2,
  });
  return within(heading.closest("section") as HTMLElement);
}

const calls = (command: string) =>
  mock.calls.filter((c) => c.command === command);

describe("terminal command", () => {
  it("installs the link only when the button is pressed", async () => {
    const { user } = renderApp();
    const section = await openCli(user);

    expect(
      await section.findByText(/Not installed\. This creates the link/),
    ).toBeInTheDocument();
    expect(calls("install_cli")).toHaveLength(0);

    await user.click(
      section.getByRole("button", { name: "Install `doppel` command" }),
    );

    expect(
      await section.findByText(/Installed: ~\/\.local\/bin\/doppel/),
    ).toBeInTheDocument();
    expect(calls("install_cli")[0].args).toEqual({ replace: false });
    expect(
      section.queryByRole("button", { name: "Install `doppel` command" }),
    ).not.toBeInTheDocument();
    // The folder is on the PATH in the default mock: no hint.
    expect(section.queryByRole("note")).not.toBeInTheDocument();
  });

  it("tells the user to add ~/.local/bin to the PATH when it is missing", async () => {
    mock.control.cliOnPath = false;
    const { user } = renderApp();
    const section = await openCli(user);

    await user.click(
      await section.findByRole("button", { name: "Install `doppel` command" }),
    );

    const note = await section.findByRole("note");
    expect(note).toHaveTextContent("~/.local/bin may not be on your PATH");
    expect(note).toHaveTextContent('export PATH="$HOME/.local/bin:$PATH"');
  });

  it("offers to replace a link that points somewhere else", async () => {
    mock.control.cliLink = {
      state: "points_elsewhere",
      target: "/opt/old/doppel",
    };
    const { user } = renderApp();
    const section = await openCli(user);

    expect(
      await section.findByText(/points somewhere else: \/opt\/old\/doppel/),
    ).toBeInTheDocument();
    expect(
      section.queryByRole("button", { name: "Install `doppel` command" }),
    ).not.toBeInTheDocument();

    await user.click(section.getByRole("button", { name: "Replace the link" }));

    await waitFor(() =>
      expect(calls("install_cli")[0].args).toEqual({ replace: true }),
    );
    expect(await section.findByText(/Installed:/)).toBeInTheDocument();
  });

  it("never offers to overwrite a regular file", async () => {
    mock.control.cliLink = { state: "blocked" };
    const { user } = renderApp();
    const section = await openCli(user);

    expect(await section.findByText(/will not overwrite it/)).toBeVisible();
    expect(
      section.getByRole("button", { name: "Install `doppel` command" }),
    ).toBeDisabled();
  });

  it("removes the link", async () => {
    mock.control.cliLink = { state: "installed" };
    const { user } = renderApp();
    const section = await openCli(user);

    await user.click(await section.findByRole("button", { name: "Remove" }));

    expect(await section.findByText(/Not installed/)).toBeInTheDocument();
    expect(calls("uninstall_cli")).toHaveLength(1);
  });

  it("explains why a development build cannot install it", async () => {
    mock.control.cliAvailable = false;
    const { user } = renderApp();
    const section = await openCli(user);

    expect(await section.findByText(/development build/)).toBeVisible();
    expect(
      section.getByRole("button", { name: "Install `doppel` command" }),
    ).toBeDisabled();
  });
});
