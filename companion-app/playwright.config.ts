import { defineConfig } from "@playwright/test";

const port = 4180;

// Needs a Chrome that can sign with ML-DSA. Playwright 1.66 downloads 161, which
// can; 1.63 downloaded 153, which can't. CHROME names another.
export default defineConfig({
  testDir: "e2e",
  fullyParallel: true,
  use: {
    baseURL: `http://localhost:${port}`,
    launchOptions: { executablePath: process.env.CHROME },
  },
  webServer: [
    { command: `bun e2e/serve.js build-demo ${port}`, port },
    { command: `bun e2e/serve.js build ${port + 1}`, port: port + 1 },
  ],
});
