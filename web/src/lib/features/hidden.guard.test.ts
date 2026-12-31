// @vitest-environment node
import { globSync, readFileSync } from "node:fs";
import { expect, it } from "vitest";

it("keeps private tracking out of unrelated UI and email", () => {
  const paths = globSync([
    "src/**/*.{ts,tsx}",
    "../api/server/templates/**/*.*",
    "../api/{server,crates/*}/src/**/*.{rs,json}",
    "public/**/*.{js,html,json,txt}",
  ]);
  const named = paths.filter(
    (path) =>
      !path.includes(".test.") &&
      /bowel|bristol/i.test(path + "\n" + readFileSync(path, "utf8"))
  );
  expect(named.sort()).toEqual([
    // An operator command that must notice an account's own entries.
    "../api/server/src/demo/mod.rs",
    "../api/server/src/mobile_settings.rs",
    "../api/server/src/public/app_watching/rehearsal.rs",
    "../api/server/src/public/consent.json",
    "../api/server/src/public/mcp/catalog.json",
    "../api/server/src/public/mcp/native.rs",
    "../api/server/src/public/mcp/native/private_log.rs",
    "../api/server/src/public/week.rs",
    "../api/server/src/writer_db.rs",
  ]);
});
