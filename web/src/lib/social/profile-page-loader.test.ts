// @vitest-environment node
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { loadProfilePage, openProfileById } from "./profile-page-loader";

const get = vi.fn<typeof fetch>();
const options = {
  mode: "same-origin",
  credentials: "same-origin",
  cache: "no-store",
  redirect: "error",
};
const username = "ada";
const profile = {
  user: { username, displayName: "Ada" },
  viewerState: { relationship: null, canViewActivities: true },
  settings: { visibility: "public" },
  counts: { friends: 2 },
  activities: [{ startTime: null, createdAt: "2026-01-01T00:00:00.000Z" }],
};
const toProfile = { options: { to: "/u/$username", params: { username } } };

beforeEach(() => {
  vi.stubGlobal("fetch", get);
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.resetAllMocks();
});

it("keeps signed-out profile data and ISO dates, and encodes an opaque id once", async () => {
  get
    .mockResolvedValueOnce(Response.json(profile))
    .mockResolvedValueOnce(Response.json({ username }));
  expect(await loadProfilePage({ username })).toEqual(profile);
  await expect(openProfileById({ id: "a/b+?&id=x" })).rejects.toMatchObject(
    toProfile
  );
  expect(get.mock.calls).toEqual([
    ["/api/social/profile/ada", options],
    ["/api/profile/address?id=a%2Fb%2B%3F%26id%3Dx", options],
  ]);
});

it("only redirects to Settings for an explicit null username", async () => {
  get
    .mockResolvedValueOnce(Response.json({ username: null }))
    .mockResolvedValueOnce(Response.json({}))
    .mockResolvedValueOnce(new Response("private", { status: 403 }));
  const visit = () => openProfileById({ id: "a" });
  await expect(visit()).rejects.toMatchObject({
    options: {
      to: "/dashboard/settings/account",
      hash: "username",
      hashScrollIntoView: false,
    },
  });
  await expect(visit()).rejects.toThrow("Failed to load profile");
  await expect(visit()).rejects.toThrow("Failed to load profile");
});

it("treats hidden profiles as missing and never fetches an invalid path", async () => {
  get.mockImplementation(async () => new Response(null, { status: 404 }));
  const missing = { isNotFound: true };
  await expect(
    loadProfilePage({ username: "../search" })
  ).rejects.toMatchObject(missing);
  expect(get).not.toHaveBeenCalled();
  await expect(loadProfilePage({ username })).rejects.toMatchObject(missing);
  await expect(openProfileById({ id: "a" })).rejects.toMatchObject(missing);
});

it("rejects forbidden profiles, HTML fallbacks and server errors", async () => {
  get
    .mockResolvedValueOnce(
      Response.json({ error: "Forbidden" }, { status: 403 })
    )
    .mockResolvedValueOnce(new Response("<html>"))
    .mockResolvedValueOnce(
      Response.json({ error: "private" }, { status: 500 })
    );
  for (let i = 0; i < 3; i++) {
    await expect(loadProfilePage({ username })).rejects.toThrow(
      "Failed to load profile"
    );
  }
});
