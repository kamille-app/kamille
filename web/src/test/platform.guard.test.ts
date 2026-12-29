// @vitest-environment node
import { globSync, readFileSync } from "node:fs";
import { expect, it } from "vitest";

const read = (file: string) => readFileSync(file, "utf8");

it("keeps the web build free of server routes and database packages", () => {
  expect(
    globSync([
      "src/routes/api/**/*.*",
      "src/lib/db/**/*.ts",
      "server.ts",
      "nitro.config.ts",
      "drizzle.config.ts",
    ])
  ).toEqual([]);
  const { dependencies, devDependencies } = JSON.parse(read("package.json"));
  for (const name of [
    "drizzle-orm",
    "drizzle-kit",
    "better-auth",
    "react-email",
    "nitro",
  ]) {
    expect({ ...dependencies, ...devDependencies }).not.toHaveProperty(name);
  }
  for (const file of globSync("src/**/*.{ts,tsx}")) {
    if (!file.includes(".test."))
      expect(read(file), file).not.toMatch(
        /\bcreateServerFn\b|["'](?:drizzle-orm|better-auth|@tanstack\/react-start\/server|postgres|bullmq)(?:\/|["'])/
      );
  }
});
