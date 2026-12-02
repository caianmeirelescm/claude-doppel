import "@testing-library/jest-dom/vitest";

import { afterEach, beforeEach } from "vitest";

import { mock } from "../lib/mock";

// Every test starts from the default scenario (Claude installed, three sample instances).
beforeEach(() => mock.reset("default"));

afterEach(() => {
  mock.control.hold = null;
  mock.control.failNext = null;
});
