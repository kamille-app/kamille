// @vitest-environment node
import { globSync, readFileSync } from "node:fs";
import { expect, it } from "vitest";

/**
 * Both ways to sign an upload: by its key, and from what a feature has saved
 * about it. The layer check of the crates lists who may do more with a key.
 */
const SIGNS = /\b(?:presign_put(?:_at)?|signed_put)\b/;

it("restricts signing uploads to the reviewed Rust files", () => {
  const files = globSync("../api/{server,crates/*}/src/**/*.rs").filter(
    (file) => SIGNS.test(readFileSync(file, "utf8"))
  );
  expect(files.sort()).toEqual([
    "../api/crates/platform/src/files.rs",
    "../api/crates/platform/src/uploads.rs",
    "../api/server/src/public/app_account/picture.rs",
    "../api/server/src/public/app_fitness/changes/checkins.rs",
    "../api/server/src/public/app_imports.rs",
    "../api/server/src/public/media/imports.rs",
    "../api/server/src/public/nutrition_routes/photos.rs",
    "../api/server/src/public/uploads.rs",
  ]);
});
