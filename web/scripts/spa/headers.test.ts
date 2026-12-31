// @vitest-environment node
import { expect, it } from "vitest";
import { hsts } from "./headers.ts";

it("asks browsers for HTTPS on the site's own host by default", () => {
  expect(hsts()).toBe("max-age=31536000");
  expect(hsts("")).toBe("max-age=31536000");
});

it("covers subdomains and preload lists only when the build asks for it", () => {
  for (const value of [
    "max-age=0",
    "max-age=63072000; includeSubDomains",
    "max-age=31536000; includeSubDomains; preload",
  ])
    expect(hsts(value)).toBe(value);
  for (const value of [
    "1",
    "max-age=31536000; preload",
    "max-age=31536000;includeSubDomains",
    "max-age=31536000\n  X-Other: 1",
    'max-age=31536000"',
  ])
    expect(() => hsts(value), value).toThrow("VITE_KAMILLE_HSTS");
});
