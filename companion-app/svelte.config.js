import adapter from "@sveltejs/adapter-static";
import { vitePreprocess } from "@sveltejs/vite-plugin-svelte";

/** @type {import('@sveltejs/kit').Config} */
const config = {
  preprocess: vitePreprocess(),
  kit: {
    // Plain files: the website has no server, and talks only to the lock.
    adapter: adapter({ pages: process.env.BUILD_DIR ?? "build", fallback: "index.html" }),
    // Nothing from other addresses may run here, because this page can unlock a door.
    csp: {
      mode: "hash",
      directives: {
        "default-src": ["none"],
        "script-src": ["self", "wasm-unsafe-eval"],
        "style-src": ["self", "unsafe-inline"],
        "img-src": ["self", "data:"],
        "font-src": ["self"],
        "connect-src": ["self"],
        "media-src": ["self", "blob:"],
        "base-uri": ["none"],
        "form-action": ["none"],
      },
    },
  },
};

export default config;
