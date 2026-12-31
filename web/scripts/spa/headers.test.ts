// @vitest-environment node
import { spawnSync } from "node:child_process";
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { connectSources } from "../../src/lib/http/content-security-policy.ts";
import { hsts } from "./headers.ts";
import { siteOrigins } from "./redirects.ts";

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

describe("when the web container starts", () => {
  const bin = mkdtempSync(join(tmpdir(), "start-web-"));
  afterAll(() => rmSync(bin, { recursive: true, force: true }));
  writeFileSync(join(bin, "cp"), "#!/bin/sh\n");
  writeFileSync(
    join(bin, "caddy"),
    "#!/bin/sh\nprintf '%s' \"started ${KAMILLE_HSTS-default} ${KAMILLE_STORAGE_ORIGIN-default}\"\n"
  );
  for (const name of ["cp", "caddy"]) chmodSync(join(bin, name), 0o755);
  const start = (env: Record<string, string>) =>
    spawnSync("sh", [join(import.meta.dirname, "../../start.sh")], {
      encoding: "utf8",
      env: { PATH: `${bin}:${process.env.PATH}`, ...env },
    });
  const refuses = (name: string, value: string) => {
    const result = start({ [name]: value });
    expect(result.status, value).toBe(1);
    expect(result.stdout, value).toBe("");
    expect(result.stderr, value).toContain(`${name} must look like`);
  };

  it("uses the defaults for missing and empty settings", () => {
    expect(start({}).stdout).toBe("started default default");
    expect(start({ KAMILLE_HSTS: "", KAMILLE_STORAGE_ORIGIN: "" }).stdout).toBe(
      "started default default"
    );
  });

  it("applies the build's HTTPS rule", () => {
    for (const value of accepted)
      expect(start({ KAMILLE_HSTS: value }).stdout).toBe(
        `started ${value} default`
      );
    for (const value of refused) refuses("KAMILLE_HSTS", value);
  });

  it("applies the build's rule for the storage origin", () => {
    const build = (value: string) =>
      connectSources(
        siteOrigins({ VITE_KAMILLE_STORAGE_ORIGIN: value }).storage
      );
    const named = [
      "https://storage.example.org",
      "https://storage.example.org:9000",
      "https://192.0.2.7",
    ];
    for (const value of named) expect(build(value)).toContain(value);
    // The default of compose.yaml, and the public origin of local HTTP.
    for (const value of [...named, "https:", "http://localhost:8080"])
      expect(start({ KAMILLE_STORAGE_ORIGIN: value }).stdout).toBe(
        `started default ${value}`
      );
    for (const value of [
      "storage.example.org",
      "https://",
      "*",
      "https://storage.example.org/",
      "https://storage.example.org/bucket",
      "https://storage.example.org?x=1",
      "https://user:pass@storage.example.org",
      "https://Storage.example.org",
      "https://storage.example.org:port",
      "https://storage.example.org https://other.example.org",
      "https://storage.example.org; script-src *",
      'https://storage.example.org"',
      "https://storage.example.org{$HOME}",
      "https://storage.example.org\nhttps://other.example.org",
      "https://storage.example.org\n",
      "ftp://storage.example.org",
    ]) {
      expect(() => build(value), value).toThrow();
      refuses("KAMILLE_STORAGE_ORIGIN", value);
    }
  });
});
