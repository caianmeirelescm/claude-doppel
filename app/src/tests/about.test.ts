import { screen, within } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";

import { mock } from "../lib/mock";
import { CREDITS_ARTICLE_URL } from "../lib/strings";
import { instancesScreen, renderApp } from "./helpers";

afterEach(() => {
  vi.restoreAllMocks();
});

/** Opens the About page and returns the credits section. */
async function openCredits(user: ReturnType<typeof renderApp>["user"]) {
  await instancesScreen();
  await user.click(screen.getByRole("button", { name: "About" }));
  const heading = await screen.findByRole("heading", {
    name: "Credits",
    level: 2,
  });
  return within(heading.closest("section") as HTMLElement);
}

describe("about page credits", () => {
  it("links Rafael Pazini's article and drops the Windows references", async () => {
    mock.reset();
    const { user } = renderApp();
    const credits = await openCredits(user);

    const link = credits.getByRole("link", {
      name: /Claude Desktop com duas contas no macOS/,
    });
    expect(link).toHaveAttribute("href", CREDITS_ARTICLE_URL);
    expect(credits.getByText(/Rafael Pazini/)).toBeInTheDocument();
    expect(credits.queryByText(/vodongha|Zoltak|Windows/)).toBeNull();
  });

  it("opens the article in the browser", async () => {
    mock.reset();
    const open = vi.spyOn(window, "open").mockReturnValue(null);
    const { user } = renderApp();
    const credits = await openCredits(user);

    await user.click(
      credits.getByRole("link", { name: /Claude Desktop com duas contas/ }),
    );
    expect(open).toHaveBeenCalledWith(
      CREDITS_ARTICLE_URL,
      "_blank",
      "noopener",
    );
  });
});
