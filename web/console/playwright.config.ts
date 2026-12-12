import { defineConfig } from "@playwright/test";
export default defineConfig({
  testDir: "test",
  use: { baseURL: "http://127.0.0.1:15176", headless: true },
  webServer: {
    command: "pnpm dev --port 15176",
    url: "http://127.0.0.1:15176",
    reuseExistingServer: false,
  },
});
