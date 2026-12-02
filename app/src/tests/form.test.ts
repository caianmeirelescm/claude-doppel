import { screen, waitFor, within } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";

import { mock } from "../lib/mock";
import { badgeError, cleanBadge, nameError } from "../lib/validate";
import { card, deferred, instancesScreen, renderApp } from "./helpers";

async function openCreate(user: ReturnType<typeof renderApp>["user"]) {
  await instancesScreen();
  await user.click(await screen.findByRole("button", { name: "New instance" }));
  return screen.findByRole("dialog", { name: "New instance" });
}

describe("name and badge rules", () => {
  it("mirror the backend", () => {
    expect(nameError("")).toBe("Enter a name.");
    expect(nameError("   ")).toBe("Enter a name.");
    expect(nameError("a/b")).toMatch(/cannot contain/);
    expect(nameError(".hidden")).toMatch(/dot/);
    expect(nameError("claude")).toMatch(/Claude/);
    expect(nameError("x".repeat(41))).toMatch(/40/);
    expect(nameError("Work")).toBeNull();
    expect(badgeError("")).toBeNull();
    expect(badgeError("W1")).toBeNull();
    expect(badgeError("abc")).not.toBeNull();
    expect(cleanBadge("w-x y")).toBe("WX");
  });
});

describe("name rules of Windows", () => {
  const forbidden = ['a"b', "a?b", "a*b", "a|b", "a<b", "a>b"];
  it.each(forbidden)("refuse %s", (name) => {
    expect(nameError(name, true)).toMatch(/cannot contain/);
    expect(nameError(name, false)).toBeNull();
  });

  it.each(["Work.", "Work. "])("refuse the final dot of %j", (name) => {
    expect(nameError(name, true)).toMatch(/end with a dot/);
    expect(nameError(name, false)).toBeNull();
  });

  const devices = ["CON", "nul", "Com1", "lpt³", "CONIN$", "nul.txt", "Con .x"];
  it.each(devices)("refuse the device name %s", (name) => {
    expect(nameError(name, true)).toMatch(/reserves/);
    expect(nameError(name, false)).toBeNull();
  });

  const fine = ["Console", "COM", "COM0", "COM10", "My CON", "Work 2.0"];
  it.each(fine)("accept %s", (name) => {
    expect(nameError(name, true)).toBeNull();
  });
});

describe("create form", () => {
  it("validates the name inline", async () => {
    const { user } = renderApp();
    const dialog = await openCreate(user);
    const form = within(dialog);

    await user.click(form.getByRole("button", { name: "Create instance" }));
    expect(await form.findByText("Enter a name.")).toBeInTheDocument();
    expect(form.getByLabelText("Name")).toHaveAttribute("aria-invalid", "true");
    expect(mock.calls.some((c) => c.command === "create_instance")).toBe(false);

    await user.type(form.getByLabelText("Name"), "a/b");
    expect(form.getByText(/cannot contain/)).toBeInTheDocument();
  });

  it("shows the invalid error of the backend under the name", async () => {
    const { user } = renderApp();
    const dialog = await openCreate(user);
    const form = within(dialog);

    await user.type(form.getByLabelText("Name"), "Work");
    await user.click(form.getByRole("button", { name: "Create instance" }));

    expect(await form.findByText(/already exists/)).toBeInTheDocument();
    expect(form.getByLabelText("Name")).toHaveAttribute("aria-invalid", "true");
    // Still open, nothing busy, and the user can fix the name.
    expect(form.getByRole("button", { name: "Create instance" })).toBeEnabled();
  });

  it("renders progress from the build events and disables the controls", async () => {
    const hold = deferred();
    mock.control.hold = hold.promise;
    const { user } = renderApp();
    const dialog = await openCreate(user);
    const form = within(dialog);

    await user.type(form.getByLabelText("Name"), "Client");
    await user.click(form.getByRole("button", { name: "Create instance" }));

    // The mock emits validate, copy and wrap, then waits: index 2 of 10 steps is 22 %.
    const bar = await form.findByRole("progressbar");
    await waitFor(() => expect(bar).toHaveAttribute("aria-valuenow", "22"));
    expect(form.getByText("Installing the launcher")).toBeInTheDocument();
    expect(form.getByLabelText("Name")).toBeDisabled();
    expect(form.getByRole("button", { name: "Cancel" })).toBeDisabled();
    expect(form.getByRole("button", { name: "Building…" })).toBeDisabled();

    // Events from the backend move the bar: index / (total - 1).
    mock.emit("build-progress", {
      instanceKey: "Client",
      step: "sign",
      index: 5,
      total: 10,
      label: "Signing",
    });
    await waitFor(() => expect(bar).toHaveAttribute("aria-valuenow", "56"));
    expect(form.getByText("Signing")).toBeInTheDocument();

    hold.release();
    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: "New instance" }),
      ).not.toBeInTheDocument(),
    );
    expect(await card("Client")).toBeInTheDocument();
  });

  it("shows a failed build with a Retry that builds again", async () => {
    mock.control.failNext = {
      code: "failed",
      message: "Signing failed: identity not found",
    };
    const { user } = renderApp();
    const dialog = await openCreate(user);
    const form = within(dialog);

    await user.type(form.getByLabelText("Name"), "Client");
    await user.click(form.getByRole("button", { name: "Create instance" }));

    const alert = await form.findByRole("alert");
    expect(alert).toHaveTextContent("Signing failed: identity not found");
    expect(form.getByLabelText("Name")).toBeEnabled();

    await user.click(form.getByRole("button", { name: "Retry" }));
    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: "New instance" }),
      ).not.toBeInTheDocument(),
    );
    expect(await card("Client")).toBeInTheDocument();
    expect(
      mock.calls.filter((c) => c.command === "create_instance"),
    ).toHaveLength(2);
  });

  it("explains a busy backend", async () => {
    mock.control.failNext = { code: "busy", message: "raw backend text" };
    const { user } = renderApp();
    const dialog = await openCreate(user);
    const form = within(dialog);
    await user.type(form.getByLabelText("Name"), "Client");
    await user.click(form.getByRole("button", { name: "Create instance" }));
    expect(await form.findByRole("alert")).toHaveTextContent(
      "Another build is running",
    );
  });

  it("submits with Enter and closes with Escape", async () => {
    const { user } = renderApp();
    const dialog = await openCreate(user);
    await user.type(within(dialog).getByLabelText("Name"), "Client{Enter}");
    expect(await card("Client")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "New instance" }));
    await screen.findByRole("dialog", { name: "New instance" });
    await user.keyboard("{Escape}");
    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: "New instance" }),
      ).not.toBeInTheDocument(),
    );
  });

  it("sends the chosen icon, badge and options", async () => {
    const { user } = renderApp();
    const dialog = await openCreate(user);
    const form = within(dialog);
    await user.type(form.getByLabelText("Name"), "Client");
    await user.click(form.getByRole("button", { name: "Green preset" }));
    await user.type(form.getByLabelText("Badge"), "c1");
    await user.click(
      form.getByRole("switch", { name: /Check for Claude updates/ }),
    );
    await user.click(form.getByText("Advanced"));
    await user.type(
      form.getByLabelText("Separate Claude Code settings folder"),
      "~/.claude-client",
    );
    await user.click(form.getByRole("button", { name: "Create instance" }));
    await card("Client");

    const call = mock.calls.find((c) => c.command === "create_instance");
    expect(call?.args?.req).toEqual({
      name: "Client",
      icon: { type: "preset", bg: "#2E8B57", star: "#FFFFFF", badge: "C1" },
      update_check: false,
      claude_config_dir: "~/.claude-client",
    });
  });
});

describe("edit form", () => {
  it("sends only what changed", async () => {
    const { user } = renderApp();
    await instancesScreen();
    const work = within(await card("Side project"));
    await user.click(work.getByRole("button", { name: "Edit" }));
    const dialog = await screen.findByRole("dialog", {
      name: "Edit Side project",
    });
    const form = within(dialog);

    await user.click(form.getByRole("button", { name: "Save changes" }));
    expect(await form.findByText("Nothing to change.")).toBeInTheDocument();
    expect(mock.calls.some((c) => c.command === "edit_instance")).toBe(false);

    await user.click(
      form.getByRole("switch", { name: /Check for Claude updates/ }),
    );
    await user.click(form.getByRole("button", { name: "Save changes" }));
    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: "Edit Side project" }),
      ).not.toBeInTheDocument(),
    );
    const call = mock.calls.find((c) => c.command === "edit_instance");
    expect(call?.args?.req).toEqual({ update_check: true });
  });
});

describe("icon preview", () => {
  it("shows a spinner while the new preview renders", async () => {
    const gate = deferred();
    mock.control.holdPreview = gate.promise;
    const { user } = renderApp();
    const dialog = within(await openCreate(user));

    await user.click(dialog.getByRole("button", { name: /Blue/ }));
    expect(
      await dialog.findByRole("status", { name: "Rendering the preview…" }),
    ).toBeInTheDocument();

    gate.release();
    await waitFor(() =>
      expect(
        dialog.queryByRole("status", { name: "Rendering the preview…" }),
      ).not.toBeInTheDocument(),
    );
  });
});
