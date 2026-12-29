#!/usr/bin/env bun

const execPath = process.env.npm_execpath ?? "";
const userAgent = process.env.npm_config_user_agent ?? "";

const isBunExecPath = execPath.toLowerCase().includes("bun");
const isBunUserAgent = userAgent.toLowerCase().includes("bun/");

if (!(isBunExecPath && isBunUserAgent)) {
  console.error(
    "This project requires Bun for script execution. Please use `bun run <script>` instead of `npm run <script>`."
  );
  console.error(`Detected npm_execpath: ${execPath || "<empty>"}`);
  console.error(`Detected user agent: ${userAgent || "<empty>"}`);
  process.exit(1);
}

if (process.env.CI) {
  console.log("Bun runtime confirmed in CI.");
}
