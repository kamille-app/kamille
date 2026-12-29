import { readFileSync } from "node:fs";
import path from "node:path";
import { ZXING_WASM_VERSION } from "barcode-detector/ponyfill";
import { describe, expect, it } from "vitest";

function dependencies(file: string): Record<string, string> {
  return JSON.parse(readFileSync(path.resolve(file), "utf8")).dependencies;
}

describe("barcode ponyfill WebAssembly", () => {
  // barcode-ponyfill.ts serves zxing-wasm's own .wasm file. It must be the
  // release the ponyfill's JavaScript was built for.
  it("pins zxing-wasm to the version barcode-detector uses", () => {
    const pinned = dependencies("package.json")["zxing-wasm"];
    expect(pinned).toBe(
      dependencies("node_modules/barcode-detector/package.json")["zxing-wasm"]
    );
    expect(pinned).toBe(ZXING_WASM_VERSION);
  });
});
