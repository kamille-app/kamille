// @vitest-environment node
import { globSync, readFileSync } from "node:fs";
import { expect, it } from "vitest";

it("keeps private tracking out of unrelated UI and email", () => {
  const paths = globSync([
    "src/**/*.{ts,tsx}",
    "../api/templates/**/*.*",
    "../api/src/**/*.{rs,json}",
    "public/**/*.{js,html,json,txt}",
  ]);
  const named = paths.filter(
    (path) =>
      !path.includes(".test.") &&
      /bowel|bristol/i.test(path + "\n" + readFileSync(path, "utf8"))
  );
  expect(named.sort()).toEqual([
    "../api/src/mobile_settings.rs",
    "../api/src/public/app_watching/rehearsal.rs",
    "../api/src/public/consent.json",
    "../api/src/public/mcp/catalog.json",
    "../api/src/public/mcp/native.rs",
    "../api/src/public/mcp/native/private_log.rs",
    "../api/src/public/week.rs",
    "../api/src/writer_db.rs",
  ]);
});
