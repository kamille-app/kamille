import { redirect } from "@tanstack/react-router";

export async function loadProfilePage(params: { username: string }) {
  const { fetchProfile } = await import("./profile-page.spa");
  return fetchProfile(params.username);
}

/**
 * `/u/id/<id>` has no page of its own. It leads to the profile, or, for an
 * account without a username, to where one is chosen: a profile's address,
 * its share link and its lists all go by username.
 */
export async function openProfileById(params: { id: string }): Promise<never> {
  const { fetchProfileAddress } = await import("./profile-page.spa");
  const { username } = await fetchProfileAddress(params.id);
  throw username
    ? redirect({ to: "/u/$username", params: { username } })
    : redirect({
        to: "/dashboard/settings/account",
        hash: "username",
        // Settings scrolls to it, below the top bar, and marks it.
        hashScrollIntoView: false,
      });
}
