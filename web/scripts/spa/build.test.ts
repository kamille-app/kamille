// @vitest-environment node
import { expect, it } from "vitest";
import { resolveConfig } from "vite";
import config from "../../vite.config.ts";
import { sourceCodeUrl } from "../../src/lib/source-code-url.ts";

it("serves the Start shell in development and builds only one public client", async () => {
  const dev = await resolveConfig({}, "serve");
  expect(dev.server).toMatchObject({
    host: "127.0.0.1",
    port: 58081,
    strictPort: true,
  });
  expect(dev.define?.["process.env.TSS_SHELL"]).toBe('"true"');
  const build = await resolveConfig({}, "build");
  expect(build.environments.client.build.outDir).toBe("dist/spa/client");
  expect(build.envDir).toBe(false);
});

function target(url: string) {
  return Object.entries(config.server?.proxy ?? {}).find(([key]) =>
    new RegExp(key).test(url)
  )?.[1];
}

it("forwards only API and protocol requests to local Rust", () => {
  for (const path of [
    "/api/dashboard/bootstrap?timeZone=0",
    "/api/oauth/consent?state=a%2Bb",
    "/api/integrations/strava/callback?code=test",
    "/mcp",
    "/mcp?test=1",
    "/.well-known/oauth-protected-resource/mcp",
    "/oauth/authorize?state=1",
    "/oauth/register",
    "/oauth/token",
    "/oauth/revoke",
    "/healthz",
    "/readyz",
  ]) {
    expect(target(path), path).toBe("http://127.0.0.1:8080");
  }
  for (const path of [
    "/oauth/consent?state=a%2Bb",
    "/dashboard/books",
    "/apiary",
    "/mcp-client",
    "/xwell-known",
    "/oauth/authorized",
    "/_serverFn/id",
  ]) {
    expect(target(path), path).toBeUndefined();
  }
});

it("only accepts full Git revisions for the public source link", () => {
  const repository = "https://github.com/kamille-app/kamille";
  const revision = "1234567890abcdef".repeat(2) + "01234567";
  expect(sourceCodeUrl()).toBe(repository);
  expect(sourceCodeUrl("")).toBe(repository);
  expect(sourceCodeUrl(revision)).toBe(`${repository}/tree/${revision}`);
  const sha256 = "1234567890abcdef".repeat(4);
  expect(sourceCodeUrl(sha256.toUpperCase())).toBe(
    `${repository}/tree/${sha256}`
  );
  for (const invalid of [
    sha256.slice(1),
    sha256 + "f",
    "x".repeat(64),
    "main",
    "abcdef0",
    "../",
    "x".repeat(40),
    revision + "/tree",
  ]) {
    expect(() => sourceCodeUrl(invalid)).toThrow("VITE_KAMILLE_REVISION");
  }
});

it("links a modified version to its own public source", () => {
  const own = "https://git.example.org/my-kamille/tree/my-release";
  const revision = "0123456789".repeat(4);
  expect(sourceCodeUrl(undefined, own)).toBe(own);
  expect(sourceCodeUrl(revision, own)).toBe(own);
  expect(sourceCodeUrl(revision, "")).toContain(revision);
  expect(() => sourceCodeUrl("main", own)).toThrow("VITE_KAMILLE_REVISION");
  for (const invalid of [
    "http://git.example.org/my-kamille",
    "javascript:alert(1)",
    "git.example.org",
    "https://",
    "https://user:password@git.example.org/my-kamille",
  ]) {
    expect(() => sourceCodeUrl(undefined, invalid)).toThrow(
      "VITE_KAMILLE_SOURCE_URL"
    );
  }
});
