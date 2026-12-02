import { screen, waitFor, within } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";

import { mock } from "../lib/mock";
import { deferred, instancesScreen, renderApp } from "./helpers";

/** Opens the Settings page and returns the signing section. */
async function openSigning(user: ReturnType<typeof renderApp>["user"]) {
  await instancesScreen();
  await user.click(screen.getByRole("button", { name: "Settings" }));
  const heading = await screen.findByRole("heading", {
    name: "Signing",
    level: 2,
  });
  return within(heading.closest("section") as HTMLElement);
}

const setups = () =>
  mock.calls.filter((c) => c.command === "setup_local_signing");

describe("signing settings", () => {
  it("shows the certificate as ready, without a setup button", async () => {
    const { user } = renderApp();
    const section = await openSigning(user);

    expect(
      await section.findByText("Ready · valid until 2046-12-02"),
    ).toBeInTheDocument();
    expect(
      section.queryByRole("button", { name: "Set up signing" }),
    ).not.toBeInTheDocument();
    expect(
      section.getByRole("radio", {
        name: /^Doppel Local Signing \(recommended\)/,
      }),
    ).toBeChecked();
  });

  it("offers the other certificates of the keychain but not the local one twice", async () => {
    const { user } = renderApp();
    const section = await openSigning(user);

    const picker = await section.findByRole("combobox", {
      name: "Use another certificate",
    });
    const options = within(picker)
      .getAllByRole("option")
      .map((o) => o.textContent);
    expect(options).toContain(
      "Apple Development: Example Developer (ABCDE12345)",
    );
    expect(options).not.toContain("Doppel Local Signing");

    await user.selectOptions(picker, "identity:" + "A".repeat(40));
    await waitFor(() =>
      expect(
        mock.calls.find((c) => c.command === "set_setting")?.args,
      ).toMatchObject({
        key: "signing",
        value: "identity:" + "A".repeat(40),
      }),
    );
  });

  it("warns that ad-hoc signing loses the privacy permissions", async () => {
    const { user } = renderApp();
    const section = await openSigning(user);
    expect(section.queryByRole("alert")).not.toBeInTheDocument();

    await user.click(section.getByRole("radio", { name: /Ad-hoc/ }));

    expect(await section.findByRole("alert")).toHaveTextContent(
      "macOS forgets the privacy permissions",
    );
  });

  it("sets up the certificate when it does not exist yet", async () => {
    mock.reset("no-signing");
    const { user } = renderApp();
    const section = await openSigning(user);

    expect(await section.findByText("Not set up")).toBeInTheDocument();
    expect(
      section.getByText(/macOS will ask for your password once/),
    ).toBeVisible();
    // Nothing is created until the button is pressed.
    expect(setups()).toHaveLength(0);

    await user.click(section.getByRole("button", { name: "Set up signing" }));

    expect(
      await screen.findByText("Doppel Local Signing was created."),
    ).toBeInTheDocument();
    expect(setups()).toHaveLength(1);
    expect(setups()[0].args).toEqual({ renew: false });
    expect(
      await section.findByText("Ready · valid until 2046-12-02"),
    ).toBeInTheDocument();
    expect(
      section.queryByRole("button", { name: "Set up signing" }),
    ).not.toBeInTheDocument();
  });

  it("shows a working state while macOS asks for the password", async () => {
    mock.reset("no-signing");
    const gate = deferred();
    mock.control.holdSetup = gate.promise;
    const { user } = renderApp();
    const section = await openSigning(user);

    await user.click(
      await section.findByRole("button", { name: "Set up signing" }),
    );

    const waiting = await section.findByRole("button", {
      name: "Waiting for macOS…",
    });
    expect(waiting).toBeDisabled();

    gate.release();
    await section.findByText("Ready · valid until 2046-12-02");
  });

  it("reports a cancelled password dialog and lets the user try again", async () => {
    mock.reset("no-signing");
    mock.control.failSetup = {
      code: "failed",
      message: "the password dialog was cancelled",
    };
    const { user } = renderApp();
    const section = await openSigning(user);

    await user.click(
      await section.findByRole("button", { name: "Set up signing" }),
    );

    expect(await section.findByRole("alert")).toHaveTextContent(
      "the password dialog was cancelled",
    );
    expect(section.getByText("Not set up")).toBeInTheDocument();

    await user.click(section.getByRole("button", { name: "Set up signing" }));
    await section.findByText("Ready · valid until 2046-12-02");
    expect(section.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("asks for the trust again when the certificate exists but is not trusted", async () => {
    mock.reset("untrusted");
    const { user } = renderApp();
    const section = await openSigning(user);

    expect(await section.findByText("Needs trust")).toBeInTheDocument();
    expect(
      section.getByText(
        /keeps the certificate|keeps? the certificate|keeps the certificate,/i,
      ),
    ).toBeInTheDocument();

    await user.click(section.getByRole("button", { name: "Set up signing" }));

    expect(
      await screen.findByText("Doppel Local Signing is trusted again."),
    ).toBeInTheDocument();
    await section.findByText("Ready · valid until 2046-12-02");
  });

  it("warns before the certificate expires and renews only on request", async () => {
    mock.reset("expiring");
    const { user } = renderApp();
    const section = await openSigning(user);

    expect(
      await section.findByText("Expires on 2027-01-15"),
    ).toBeInTheDocument();
    expect(
      section.getByText(/ask again for the privacy permissions/),
    ).toBeVisible();
    expect(setups()).toHaveLength(0);

    await user.click(
      section.getByRole("button", { name: "Create a new certificate" }),
    );

    expect(
      await screen.findByText(
        /Grant the privacy permissions to your instances again/,
      ),
    ).toBeInTheDocument();
    expect(setups()[0].args).toEqual({ renew: true });
  });
});

describe("first run", () => {
  it("asks for the signing step before the first instance", async () => {
    mock.reset("empty");
    mock.setLocalSigning({ state: "missing" });
    const { user } = renderApp();
    await instancesScreen();

    expect(
      await screen.findByRole("heading", { name: "Step 1: set up signing" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Create your first instance" }),
    ).toBeDisabled();

    await user.click(screen.getByRole("button", { name: "Set up signing" }));

    await waitFor(() =>
      expect(
        screen.queryByRole("heading", { name: "Step 1: set up signing" }),
      ).not.toBeInTheDocument(),
    );
    expect(
      screen.getByRole("button", { name: "Create your first instance" }),
    ).toBeEnabled();
    expect(setups()).toHaveLength(1);
  });

  it("does not create anything on its own", async () => {
    mock.reset("empty");
    mock.setLocalSigning({ state: "missing" });
    renderApp();
    await instancesScreen();
    await screen.findByRole("heading", { name: "Step 1: set up signing" });

    expect(setups()).toHaveLength(0);
  });

  it("leads to Settings for people who want another certificate", async () => {
    mock.reset("empty");
    mock.setLocalSigning({ state: "missing" });
    const { user } = renderApp();
    await instancesScreen();

    await user.click(
      await screen.findByRole("button", {
        name: "Use another certificate in Settings",
      }),
    );

    expect(
      await screen.findByRole("heading", { name: "Signing", level: 2 }),
    ).toBeInTheDocument();
  });

  it("does not show the step when the certificate is ready or instances exist", async () => {
    mock.reset("empty");
    renderApp();
    await instancesScreen();
    await screen.findByRole("button", { name: "Create your first instance" });
    expect(
      screen.queryByRole("heading", { name: "Step 1: set up signing" }),
    ).not.toBeInTheDocument();
  });

  it("disables every build entry point until signing is set up", async () => {
    mock.reset("no-signing");
    renderApp();
    await instancesScreen();
    await screen.findByRole("article", { name: "Work" });

    const newButton = screen.getByRole("button", { name: "New instance" });
    expect(newButton).toBeDisabled();
    expect(newButton).toHaveAttribute(
      "title",
      "Set up signing first (Settings → Signing).",
    );
    expect(
      screen.getByRole("button", { name: "More ways to add an instance" }),
    ).toBeDisabled();
    for (const button of screen.queryAllByRole("button", {
      name: /^(Rebuild|Update)$/,
    })) {
      expect(button).toBeDisabled();
    }
  });

  it("keeps the instances screen clean when instances already exist", async () => {
    mock.reset("no-signing");
    renderApp();
    await instancesScreen();
    await screen.findByRole("article", { name: "Work" });
    expect(
      screen.queryByRole("heading", { name: "Step 1: set up signing" }),
    ).not.toBeInTheDocument();
  });
});
