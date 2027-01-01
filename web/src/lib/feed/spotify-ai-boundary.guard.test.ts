// @vitest-environment node
import { globSync, readFileSync } from "node:fs";
import { expect, it } from "vitest";

it("keeps Spotify data and the Feed update reader out of Muse tools", () => {
  const tools = globSync([
    "../api/server/src/public/mcp{.rs,/**/*.rs}",
    "../api/crates/*/src/inbound/mcp{.rs,/**/*.rs}",
  ]);
  expect(tools).toContain("../api/server/src/public/mcp/native.rs");
  for (const file of tools)
    expect(readFileSync(file, "utf8"), file).not.toMatch(
      /spotify|feed_updates/i
    );
  expect(globSync("../api/crates/music/src/**/mcp*")).toEqual([]);
});
