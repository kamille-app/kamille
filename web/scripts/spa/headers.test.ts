// @vitest-environment node
import { spawnSync } from "node:child_process";
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, it } from "vitest";
import { hsts } from "./headers.ts";

it("asks browsers for HTTPS on the site's own host by default", () => {
  expect(hsts()).toBe("max-age=31536000");
  expect(hsts("")).toBe("max-age=31536000");
});

const accepted = [
  "max-age=0",
  "max-age=63072000; includeSubDomains",
  "max-age=31536000; includeSubDomains; preload",
];
const refused = [
  "1",
  "max-age=31536000; preload",
  "max-age=31536000;includeSubDomains",
  "max-age=31536000\n  X-Other: 1",
  "max-age=1\nmax-age=2",
  "max-age=1;\nincludeSubDomains",
  "max-age=1\n",
  'max-age=31536000"',
];

it("covers subdomains and preload lists only when the build asks for it", () => {
  for (const value of accepted) expect(hsts(value)).toBe(value);
  for (const value of refused)
    expect(() => hsts(value), value).toThrow("VITE_KAMILLE_HSTS");
});

it("applies the same rule when the web container starts", () => {
  const bin = mkdtempSync(join(tmpdir(), "start-web-"));
  try {
    writeFileSync(join(bin, "cp"), "#!/bin/sh\n");
    writeFileSync(
      join(bin, "caddy"),
      "#!/bin/sh\nprintf '%s' \"started ${KAMILLE_HSTS-default}\"\n"
    );
    for (const name of ["cp", "caddy"]) chmodSync(join(bin, name), 0o755);
    const start = (value?: string) =>
      spawnSync("sh", [join(import.meta.dirname, "../../start.sh")], {
        encoding: "utf8",
        env: {
          PATH: `${bin}:${process.env.PATH}`,
          ...(value !== undefined && { KAMILLE_HSTS: value }),
        },
      });
    expect(start().stdout).toBe("started default");
    expect(start("").stdout).toBe("started default");
    for (const value of accepted)
      expect(start(value).stdout).toBe("started " + value);
    for (const value of refused) {
      const result = start(value);
      expect(result.status, value).toBe(1);
      expect(result.stdout, value).toBe("");
      expect(result.stderr).toContain("KAMILLE_HSTS must look like");
    }
  } finally {
    rmSync(bin, { recursive: true, force: true });
  }
});
