// Headless Playwright config for the docserver-only WOPI content round-trip.
// The main playwright.config.js is headed (for the live OCIS rig); this one is
// the CI twin and runs only the local docserver spec.
const { defineConfig } = require("@playwright/test")

module.exports = defineConfig({
  testDir: "./tests/e2e/documents",
  testMatch: "wopi-docserver-content.spec.js",
  timeout: 120000,
  retries: 0,
  expect: { timeout: 30000 },
  use: {
    headless: true,
    viewport: { width: 1280, height: 720 },
    screenshot: "only-on-failure",
    launchOptions: {
      args: ["--no-sandbox", "--disable-setuid-sandbox"],
    },
  },
  outputDir: "test-results",
  projects: [{ name: "chromium", use: { browserName: "chromium" } }],
})
