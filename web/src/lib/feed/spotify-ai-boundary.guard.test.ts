// @vitest-environment node
import { globSync, readFileSync } from "node:fs";
import { expect, it } from "vitest";

/** In a folder or file of that name, or wherever the name of a tool is. */
it("keeps Spotify data and the Feed update reader out of Muse tools", () => {
  const catalog: { tools: { name: string }[]; hidden: string[] } = JSON.parse(
    readFileSync("../api/server/src/public/mcp/catalog.json", "utf8")
  );
  const names = catalog.tools.map((tool) => `"${tool.name}"`);
  const sources = globSync("../api/{server,crates/*}/src/**/*.rs").map(
    (file) => ({ file, text: readFileSync(file, "utf8") })
  );
  const tools = sources.filter(
    ({ file, text }) =>
      /\/mcp[/.]/.test(file) || names.some((name) => text.includes(name))
  );
  // The code takes the names of the hidden ones from the catalog. One test names all.
  const code = tools.filter(({ file }) => !/rehearsal|tests/.test(file));
  const missing = names.filter(
    (name) =>
      !catalog.hidden.includes(JSON.parse(name)) &&
      !code.some(({ text }) => text.includes(name))
  );
  expect(names.length).toBeGreaterThan(0);
  expect(missing, "tools that no Rust file names").toEqual([]);
  // What the music crate answers comes from Spotify too.
  for (const { file, text } of tools)
    expect(text, file).not.toMatch(/spotify|feed_updates|kamille_music/i);
});
