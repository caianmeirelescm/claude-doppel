import { screen, waitFor } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";

import { mock } from "../lib/mock";
import { card, instancesScreen, renderApp } from "./helpers";

describe("instance limit", () => {
  it("disables New instance with a tooltip showing n/max", async () => {
    mock.reset("limit");
    renderApp();
    await instancesScreen();
    await card("Work");

    const button = screen.getByRole("button", { name: "New instance" });
    expect(button).toBeDisabled();
    expect(button).toHaveAttribute(
      "title",
      expect.stringContaining("limit of 3 instances (3/3)"),
    );
    expect(screen.getByText("3/3")).toBeInTheDocument();
  });

  it("enables it again after an instance is deleted", async () => {
    mock.reset("limit");
    const { user } = renderApp();
    await instancesScreen();
    await card("Personal");
    expect(screen.getByRole("button", { name: "New instance" })).toBeDisabled();

    await user.click(screen.getByRole("button", { name: "Delete Personal" }));
    await user.click(await screen.findByRole("button", { name: "Delete" }));

    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "New instance" }),
      ).toBeEnabled(),
    );
    expect(screen.getByText("2/3")).toBeInTheDocument();
  });

  it("is open below the limit", async () => {
    renderApp();
    await instancesScreen();
    expect(
      await screen.findByRole("button", { name: "New instance" }),
    ).toBeEnabled();
    expect(screen.getByText("3/10")).toBeInTheDocument();
  });

  it("offers a friendly empty state", async () => {
    mock.reset("empty");
    renderApp();
    expect(
      await screen.findByRole("heading", { name: "No instances yet" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Create your first instance" }),
    ).toBeEnabled();
  });
});
