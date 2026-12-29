import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const DARK_BACKGROUND = "#090d16";

function pngSize(path: string) {
  const bytes = readFileSync(path);
  expect(bytes.subarray(0, 8).toString("hex")).toBe("89504e470d0a1a0a");
  expect(bytes.toString("ascii", 12, 16)).toBe("IHDR");
  return { width: bytes.readUInt32BE(16), height: bytes.readUInt32BE(20) };
}

describe("web app manifest", () => {
  const manifest = JSON.parse(readFileSync("public/manifest.json", "utf8")) as {
    id: string;
    scope: string;
    start_url: string;
    display: string;
    theme_color: string;
    background_color: string;
    icons: Array<{
      src: string;
      sizes: string;
      type: string;
      purpose: string;
    }>;
  };

  it("uses the dashboard start URL and the dark background", () => {
    expect(manifest.id).toBe("/");
    expect(manifest.scope).toBe("/");
    expect(manifest.start_url).toBe("/dashboard");
    expect(manifest.display).toBe("standalone");
    expect(manifest.theme_color).toBe(DARK_BACKGROUND);
    expect(manifest.background_color).toBe(DARK_BACKGROUND);
  });

  it("points at icon files whose pixels match the declared size", () => {
    expect(manifest.icons.length).toBeGreaterThan(0);
    for (const icon of manifest.icons) {
      expect(icon.type).toBe("image/png");
      expect(icon.src.startsWith("/icons/")).toBe(true);
      const [width, height] = icon.sizes.split("x").map(Number);
      expect(pngSize(`public${icon.src}`)).toEqual({ width, height });
    }
  });
});
