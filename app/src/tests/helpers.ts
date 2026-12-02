import { render, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";

import App from "../App.svelte";

/** Mounts the whole app against the mock backend. */
export function renderApp() {
  const user = userEvent.setup();
  const view = render(App);
  return { user, ...view };
}

/** Waits until the instances screen is shown. */
export const instancesScreen = () =>
  screen.findByRole("heading", { name: "Instances", level: 1 });

/** The card of an instance, found by its name. */
export const card = (name: string) => screen.findByRole("article", { name });

export const inCard = async (name: string) => within(await card(name));

export function deferred() {
  let release!: () => void;
  const promise = new Promise<void>((resolve) => (release = resolve));
  return { promise, release };
}
