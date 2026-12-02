import { render, screen, waitFor } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import DeleteDialog from "../components/DeleteDialog.svelte";
import type { InstanceView } from "../lib/api";
import { mock } from "../lib/mock";
import { card, instancesScreen, renderApp } from "./helpers";

const instance = {
  id: "id-1",
  name: "Personal",
  slug: "personal",
  data_dir: "~/Library/Application Support/Example/personal",
  running: false,
} as InstanceView;

describe("delete dialog", () => {
  it("keeps the login and data by default", async () => {
    const user = userEvent.setup();
    const onconfirm = vi.fn();
    render(DeleteDialog, { instance, onconfirm, oncancel: vi.fn() });

    const checkbox = screen.getByRole("checkbox", {
      name: "Also delete login and data",
    });
    expect(checkbox).not.toBeChecked();
    expect(screen.getByText(/Your login and data stay in/)).toBeInTheDocument();
    // Cancel is the default button.
    expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus();

    await user.click(screen.getByRole("button", { name: "Delete" }));
    expect(onconfirm).toHaveBeenCalledExactlyOnceWith(false);
  });

  it("deletes the data only when the box is ticked", async () => {
    const user = userEvent.setup();
    const onconfirm = vi.fn();
    render(DeleteDialog, { instance, onconfirm, oncancel: vi.fn() });

    await user.click(
      screen.getByRole("checkbox", { name: "Also delete login and data" }),
    );
    expect(screen.getByText(/will also go to the Trash/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Delete" }));
    expect(onconfirm).toHaveBeenCalledExactlyOnceWith(true);
  });

  it("cancels with the button and with Escape", async () => {
    const user = userEvent.setup();
    const oncancel = vi.fn();
    render(DeleteDialog, { instance, onconfirm: vi.fn(), oncancel });
    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(oncancel).toHaveBeenCalledTimes(2);
  });

  it("cannot delete a running instance", () => {
    render(DeleteDialog, {
      instance: { ...instance, running: true },
      onconfirm: vi.fn(),
      oncancel: vi.fn(),
    });
    expect(screen.getByRole("button", { name: "Delete" })).toBeDisabled();
  });
});

describe("deleting from the grid", () => {
  it("sends keepData=true unless the box is ticked", async () => {
    const { user } = renderApp();
    await instancesScreen();
    await card("Personal");
    await user.click(screen.getByRole("button", { name: "Delete Personal" }));
    await user.click(await screen.findByRole("button", { name: "Delete" }));

    await waitFor(() =>
      expect(screen.queryByRole("article", { name: "Personal" })).toBeNull(),
    );
    const call = mock.calls.find((c) => c.command === "delete_instance");
    expect(call?.args).toMatchObject({ keepData: true });
  });

  it("sends keepData=false when the data should go too", async () => {
    const { user } = renderApp();
    await instancesScreen();
    await card("Side project");
    await user.click(
      screen.getByRole("button", { name: "Delete Side project" }),
    );
    await user.click(
      await screen.findByRole("checkbox", {
        name: "Also delete login and data",
      }),
    );
    await user.click(screen.getByRole("button", { name: "Delete" }));

    await waitFor(() =>
      expect(
        screen.queryByRole("article", { name: "Side project" }),
      ).toBeNull(),
    );
    const call = mock.calls.find((c) => c.command === "delete_instance");
    expect(call?.args).toMatchObject({ keepData: false });
  });
});
