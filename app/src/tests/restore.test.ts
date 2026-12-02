import { screen, waitFor, within } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";

import { mock } from "../lib/mock";
import { card, deferred, instancesScreen, renderApp } from "./helpers";

type User = ReturnType<typeof renderApp>["user"];

const MORE = "More ways to add an instance";
const RESTORE_ENTRY = "Restore a deleted instance…";

async function openMenu(user: User) {
  await user.click(await screen.findByRole("button", { name: MORE }));
}

async function deleteFromGrid(user: User, name: string, withData = false) {
  await card(name);
  await user.click(screen.getByRole("button", { name: `Delete ${name}` }));
  if (withData)
    await user.click(
      await screen.findByRole("checkbox", {
        name: "Also delete login and data",
      }),
    );
  await user.click(await screen.findByRole("button", { name: "Delete" }));
  await waitFor(() =>
    expect(screen.queryByRole("article", { name })).not.toBeInTheDocument(),
  );
}

describe("the restore menu entry", () => {
  it("only appears when there are deleted instances to restore", async () => {
    const { user } = renderApp();
    await instancesScreen();
    await openMenu(user);
    expect(
      screen.getByRole("menuitem", { name: "Import an existing copy…" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("menuitem", { name: RESTORE_ENTRY }),
    ).not.toBeInTheDocument();
    await user.keyboard("{Escape}");

    await deleteFromGrid(user, "Personal");
    await openMenu(user);
    expect(
      await screen.findByRole("menuitem", { name: RESTORE_ENTRY }),
    ).toBeInTheDocument();
  });

  it("does not appear after deleting the data too", async () => {
    const { user } = renderApp();
    await instancesScreen();
    await deleteFromGrid(user, "Personal", true);
    await openMenu(user);
    expect(
      screen.queryByRole("menuitem", { name: RESTORE_ENTRY }),
    ).not.toBeInTheDocument();
  });
});

describe("the toast after deleting", () => {
  it("tells where to restore the instance when its data was kept", async () => {
    const { user } = renderApp();
    await instancesScreen();
    await deleteFromGrid(user, "Personal");
    expect(
      await screen.findByText(/Its login and data are kept: restore it from/),
    ).toBeInTheDocument();
  });

  it("is a plain message when the data went to the Trash", async () => {
    const { user } = renderApp();
    await instancesScreen();
    await deleteFromGrid(user, "Personal", true);
    expect(
      await screen.findByText("Personal was deleted."),
    ).toBeInTheDocument();
    expect(screen.queryByText(/restore it from/)).not.toBeInTheDocument();
  });
});

describe("the restore dialog", () => {
  async function openDialog(user: User) {
    await openMenu(user);
    await user.click(
      await screen.findByRole("menuitem", { name: RESTORE_ENTRY }),
    );
    return screen.findByRole("dialog", { name: "Restore a deleted instance" });
  }

  it("lists the instance and restores it with the same identity", async () => {
    const { user } = renderApp();
    await instancesScreen();
    const before = (await mock.invoke("list_instances")) as {
      instances: { name: string; bundle_id: string; data_dir: string }[];
    };
    const original = before.instances.find((i) => i.name === "Personal")!;
    await deleteFromGrid(user, "Personal");

    const dialog = within(await openDialog(user));
    const row = within(dialog.getByRole("listitem", { name: "Personal" }));
    expect(row.getByText(/^Deleted /)).toBeInTheDocument();
    expect(row.getByText(new RegExp(original.data_dir))).toBeInTheDocument();

    const gate = deferred();
    mock.control.hold = gate.promise;
    await user.click(row.getByRole("button", { name: "Restore Personal" }));
    const bar = await dialog.findByRole("progressbar");
    await waitFor(() => expect(bar).toHaveAttribute("aria-valuenow", "22"));
    expect(
      dialog.getAllByRole("button", { name: "Close" }).at(-1),
    ).toBeDisabled();
    gate.release();

    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: "Restore a deleted instance" }),
      ).not.toBeInTheDocument(),
    );
    expect(await card("Personal")).toBeInTheDocument();
    expect(await screen.findByText("Personal was restored.")).toBeVisible();
    const after = (await mock.invoke("list_instances")) as typeof before;
    const restored = after.instances.find((i) => i.name === "Personal")!;
    expect(restored.bundle_id).toBe(original.bundle_id);
    expect(restored.data_dir).toBe(original.data_dir);
    const call = mock.calls.find((c) => c.command === "restore_kept_profile");
    expect(call?.args).toMatchObject({ name: null });
    // Nothing left to restore: the menu entry is gone.
    await openMenu(user);
    expect(
      screen.queryByRole("menuitem", { name: RESTORE_ENTRY }),
    ).not.toBeInTheDocument();
  });

  it("forgets an entry without touching its data", async () => {
    mock.addKept("Old client");
    const { user } = renderApp();
    await instancesScreen();
    const dialog = within(await openDialog(user));
    expect(dialog.getByText(/stays on disk/)).toBeInTheDocument();
    await user.click(dialog.getByRole("button", { name: "Forget Old client" }));

    expect(await dialog.findByRole("status")).toHaveTextContent(
      "There are no deleted instances",
    );
    expect(
      await screen.findByText(
        /Old client was forgotten\. Its data folder is still in/,
      ),
    ).toBeInTheDocument();
    expect(mock.calls.some((c) => c.command === "forget_kept_profile")).toBe(
      true,
    );
    expect(mock.calls.some((c) => c.command === "restore_kept_profile")).toBe(
      false,
    );
  });

  it("only offers Forget when the data folder is gone", async () => {
    mock.addKept("Old client", { data_exists: false });
    const { user } = renderApp();
    await instancesScreen();
    const dialog = within(await openDialog(user));
    expect(dialog.getByText(/data folder is gone/)).toBeInTheDocument();
    expect(
      dialog.queryByRole("button", { name: "Restore Old client" }),
    ).not.toBeInTheDocument();
    expect(
      dialog.getByRole("button", { name: "Forget Old client" }),
    ).toBeEnabled();
  });

  it("asks for another name when the old one is taken", async () => {
    mock.addKept("Work", { slug: "work-old" });
    const { user } = renderApp();
    await instancesScreen();
    const dialog = within(await openDialog(user));
    await user.click(dialog.getByRole("button", { name: "Restore Work" }));

    expect(await dialog.findByRole("alert")).toHaveTextContent(
      /already exists/,
    );
    const name = await dialog.findByLabelText("Name for the restored instance");
    expect(name).toHaveValue("Work");
    await user.clear(name);
    await user.type(name, "Work old");
    await user.click(dialog.getByRole("button", { name: "Restore Work" }));

    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: "Restore a deleted instance" }),
      ).not.toBeInTheDocument(),
    );
    expect(await card("Work old")).toBeInTheDocument();
    const calls = mock.calls.filter(
      (c) => c.command === "restore_kept_profile",
    );
    expect(calls).toHaveLength(2);
    expect(calls[1].args).toMatchObject({ name: "Work old" });
  });

  it("blocks Restore at the instance limit", async () => {
    mock.reset("limit");
    mock.addKept("Old client");
    const { user } = renderApp();
    await instancesScreen();
    await user.click(await screen.findByRole("button", { name: MORE }));
    // The split button is enabled by `canBuild`; the entry is there.
    await user.click(
      await screen.findByRole("menuitem", { name: RESTORE_ENTRY }),
    );
    const dialog = within(
      await screen.findByRole("dialog", { name: "Restore a deleted instance" }),
    );
    expect(
      dialog.getByRole("button", { name: "Restore Old client" }),
    ).toBeDisabled();
  });
});

describe("editing the Claude Code folder", () => {
  it("rebuilds the instance and shows the build progress", async () => {
    const gate = deferred();
    mock.control.hold = gate.promise;
    const { user } = renderApp();
    await instancesScreen();
    const side = within(await card("Side project"));
    await user.click(side.getByRole("button", { name: "Edit" }));
    const form = within(
      await screen.findByRole("dialog", { name: "Edit Side project" }),
    );
    const dir = form.getByLabelText("Separate Claude Code settings folder");
    await user.clear(dir);
    await user.type(dir, "~/.claude-other");
    expect(
      form.getByText(/Changing it rebuilds the instance, so close it first/),
    ).toBeInTheDocument();
    await user.click(form.getByRole("button", { name: "Save changes" }));

    const bar = await form.findByRole("progressbar");
    await waitFor(() => expect(bar).toHaveAttribute("aria-valuenow", "22"));
    expect(form.getByRole("button", { name: "Building…" })).toBeDisabled();
    gate.release();

    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: "Edit Side project" }),
      ).not.toBeInTheDocument(),
    );
    const call = mock.calls.find((c) => c.command === "edit_instance");
    expect(call?.args?.req).toEqual({
      claude_config_dir: { action: "set", path: "~/.claude-other" },
    });
    const list = (await mock.invoke("list_instances")) as {
      instances: { name: string; claude_config_dir: string | null }[];
    };
    expect(
      list.instances.find((i) => i.name === "Side project")?.claude_config_dir,
    ).toBe("~/.claude-other");
  });

  it("does not rebuild for the update check alone", async () => {
    const { user } = renderApp();
    await instancesScreen();
    const side = within(await card("Side project"));
    await user.click(side.getByRole("button", { name: "Edit" }));
    const form = within(
      await screen.findByRole("dialog", { name: "Edit Side project" }),
    );
    await user.click(
      form.getByRole("switch", { name: /Check for Claude updates/ }),
    );
    await user.click(form.getByRole("button", { name: "Save changes" }));
    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: "Edit Side project" }),
      ).not.toBeInTheDocument(),
    );
    const finished = mock.calls.filter((c) => c.command === "edit_instance");
    expect(finished).toHaveLength(1);
    const result = (await mock.invoke("edit_instance", {
      key: "Side project",
      req: { update_check: false },
    })) as { rebuilt: boolean };
    expect(result.rebuilt).toBe(false);
  });
});
