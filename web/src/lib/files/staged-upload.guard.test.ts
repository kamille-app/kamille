// @vitest-environment node
import { globSync, readFileSync } from "node:fs";
import { expect, it } from "vitest";

it("restricts signing uploads to the reviewed Rust handlers", () => {
  const callers = globSync("../api/{server,crates/*}/src/**/*.rs").filter((file) =>
    /\bpresign_put(?:_at)?\b/.test(readFileSync(file, "utf8"))
  );
  expect(callers.sort()).toEqual(
    [
      "app_account/picture",
      "app_imports",
      "files",
      "media/imports",
      "nutrition_routes/photos",
      "uploads",
    ].map((f) => "../api/server/src/public/" + f + ".rs")
  );
});
