import { readdirSync, readFileSync } from "node:fs";
import { expect, it } from "vitest";
import { letterboxdDesignReview } from "@/components/watching/import/LetterboxdImport";
import { designMoviesPreview } from "@/components/watching/model";
import { publicTypes } from "../../../scripts/spa/edge/public-files";
import { designMedia } from "./media-fixture";

it("serves all sample art locally as self-contained, labeled SVGs", () => {
  const paths = new Set<string>();
  function collect(value: unknown) {
    if (!value || typeof value !== "object") return;
    for (const [key, child] of Object.entries(value)) {
      if (
        ["posterUrl", "coverUrl", "imageUrl"].includes(key) &&
        child !== null
      ) {
        expect(child).toMatch(/^\/assets\/sample-[a-z-]+\.svg$/);
        paths.add(child);
      } else {
        collect(child);
      }
    }
  }
  collect([designMedia(), designMoviesPreview, letterboxdDesignReview]);
  const files = readdirSync("public/assets")
    .filter((name) => name.startsWith("sample-"))
    .map((name) => "/assets/" + name);
  expect(files.length).toBeGreaterThan(0);
  expect(paths).toEqual(new Set(files));
  for (const path of paths) {
    expect(publicTypes(path)).toContain("image/svg+xml");
    const source = readFileSync("public" + path, "utf8");
    const doc = new DOMParser().parseFromString(source, "image/svg+xml");
    expect(doc.documentElement.localName).toBe("svg");
    expect(doc.querySelector("title")?.textContent?.trim()).toBeTruthy();
    expect(source).not.toMatch(
      /(?:href|src|on\w+)\s*=|url\(|<script|<foreignObject/i
    );
  }
});
