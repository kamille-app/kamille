import { notFound } from "@tanstack/react-router";
import {
  type Check,
  fields,
  object,
  orNull,
  text,
  textLike,
  USERNAME,
} from "@/lib/http/shape";

export const isProfileAddress = fields({ username: orNull(textLike(/./s)) });
export const isProfile = fields({
  user: fields({ username: text }),
  settings: object,
  counts: object,
  viewerState: object,
});

async function fetchProfileJson<T>(url: string, matches: Check<T>) {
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
    const body: unknown = await response.json().catch(() => null);
    if (matches(body)) {
      return body;
    }
  }
  throw new Error("Failed to load profile");
}

export function fetchProfile(username: string) {
  if (!USERNAME.test(username)) {
    throw notFound();
  }
  return fetchProfileJson(`/api/social/profile/${username}`, isProfile);
}

export function fetchProfileAddress(id: string) {
  // Only an explicit null sends the owner to Settings.
  return fetchProfileJson(
    `/api/profile/address?${new URLSearchParams({ id })}`,
    isProfileAddress
  );
}
