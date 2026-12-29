import { defineConfig } from "vitest/config";

/** Only for `bun run smoke`. These files are not `*.test.ts` on purpose. */
export default defineConfig({
  test: {
    root: import.meta.dirname,
    include: ["**/*.smoke.ts"],
    environment: "node",
    testTimeout: 60_000,
    hookTimeout: 60_000,
    reporters: ["verbose"],
  },
});
