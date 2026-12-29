import { sveltekit } from "@sveltejs/kit/vite";
import { defineConfig } from "vite";

const EMPTY = "\0no-simulator";

/** Keeps the simulated lock out of the real website, its file included. */
const withoutSimulator = {
  name: "without-simulator",
  /** @type {"pre"} */
  enforce: "pre",
  /** @param {string} id */
  resolveId: (id) => (id.endsWith("/simulated.svelte") ? EMPTY : undefined),
  /** @param {string} id */
  load: (id) => (id === EMPTY ? "export const demo = undefined;" : undefined),
};

// @ts-expect-error process is a nodejs global
const isDemo = process.env.VITE_DEMO === "1";

export default defineConfig({
  plugins: [isDemo ? undefined : withoutSimulator, sveltekit()],
});
