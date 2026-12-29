import { queryOptions } from "@tanstack/react-query";
import { sessionAvatarSrc } from "@/lib/files/stored-object-url";

export type ProfilePicturePayload = {
  picture: {
    id: string;
    fileId: string;
    visibility: "public" | "private";
    original: string;
    small: string | null;
    medium: string | null;
  } | null;
};

export async function fetchProfilePicture(): Promise<ProfilePicturePayload> {
  const response = await fetch("/api/profile/get-picture");
  if (!response.ok) {
    throw new Error("Failed to fetch profile picture");
  }
  return response.json();
}

/**
 * The signed-in person's own picture, one cached answer for the whole app.
 * A change made in this tab shows at once (it invalidates this key); one made
 * elsewhere shows within five minutes. The pages that change the picture ask
 * again each time they open.
 */
export const profilePictureQuery = queryOptions({
  queryKey: ["profilePicture"],
  queryFn: fetchProfilePicture,
  staleTime: 5 * 60_000,
});

/** Prefer the sized picture from the profile route, then a session image that is safe to load. */
export function profileAvatarSrc(
  picture: ProfilePicturePayload["picture"] | undefined,
  sessionImage: string | null | undefined,
  variant: "small" | "medium"
): string | undefined {
  const sized = variant === "small" ? picture?.small : picture?.medium;
  return sized || picture?.original || sessionAvatarSrc(sessionImage);
}
