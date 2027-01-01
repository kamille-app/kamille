// Pin the last reviewed SDK contract independently of the Rust server.
// public_api.rs checks the actual tools/list response against the catalog.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import catalog from "../server/src/public/mcp/catalog.json";

const names = new Set(catalog.tools.map((tool) => tool.name));
assert.equal(names.size, catalog.tools.length);
assert.deepEqual(catalog.hidden, [
  "log_bowel_movement",
  "list_bowel_movements",
  "update_bowel_movement",
  "delete_bowel_movement",
]);
for (const name of catalog.hidden) assert.ok(names.has(name));
assert.ok(catalog.instructions.includes("bowel"));
assert.ok(!catalog.standard.includes("bowel"));
for (const tool of catalog.tools) {
  assert.equal(tool.inputSchema.type, "object", tool.name);
  assert.equal(typeof tool.annotations.readOnlyHint, "boolean", tool.name);
  if ("required" in tool.inputSchema) {
    for (const field of tool.inputSchema.required ?? []) {
      assert.ok(Object.hasOwn(tool.inputSchema.properties, field), tool.name);
    }
  }
}
assert.equal(
  createHash("sha256").update(JSON.stringify(catalog)).digest("hex"),
  "282f5aff8b91ae3e2131eabbb63b27ff7ed860913e93a1ae83f2d13cf6746966",
  "Review changes to the public MCP contract before updating its digest."
);
