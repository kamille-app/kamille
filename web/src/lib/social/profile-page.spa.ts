import { notFound } from "@tanstack/react-router";
import { isUsername, safeParse, type, type Type } from "@/lib/validation";

const profileAddress = type({ username: "string >= 1 | null" });
const profile = type({
  user: { username: "string" },
  settings: "object",
  counts: "object",
  viewerState: "object",
});

async function fetchProfileJson<T extends Type>(url: string, schema: T) {
  const response = await fetch(url, {
    mode: "same-origin",
    credentials: "same-origin",
    cache: "no-store",
    redirect: "error",
  });
  if (response.status === 404) {
    throw notFound();
  }
  if (
    response.status === 200 &&
    response.headers.get("content-type")?.includes("application/json")
  ) {
    const result = safeParse(schema, await response.json().catch(() => null));
    if (result.success) {
      return result.data;
    }
  }
  throw new Error("Failed to load profile");
}

export function fetchProfile(username: string) {
  if (!isUsername(username)) {
    throw notFound();
  }
  return fetchProfileJson(`/api/social/profile/${username}`, profile);
}

export function fetchProfileAddress(id: string) {
  // Only an explicit null sends the owner to Settings.
  return fetchProfileJson(
    `/api/profile/address?${new URLSearchParams({ id })}`,
    profileAddress
  );
}
