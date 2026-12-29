import type { QueryClient } from "@tanstack/react-query";
import type { ProfilePicturePayload } from "@/lib/avatar/profile-picture";

const KEY = ["profilePicture"];

/**
 * Who can see the picture the account has now, asked again and never taken
 * from what a page remembers. Null when it has none. Throws when the server
 * does not say: a new picture must not be shown to more people by a guess.
 */
export async function currentPictureVisibility(
  queryClient: QueryClient
): Promise<"public" | "private" | null> {
  try {
    // One that hangs would be waited for, and not asked again.
    await queryClient.cancelQueries({ queryKey: KEY, exact: true });
    await queryClient.refetchQueries(
      { queryKey: KEY, exact: true },
      { throwOnError: true }
    );
  } catch {
    throw new Error(
      "Couldn't check who can see your picture, so nothing was uploaded. Try again."
    );
  }
  const answer = queryClient.getQueryData<ProfilePicturePayload>(KEY);
  if (!answer) {
    throw new Error(
      "Couldn't check who can see your picture, so nothing was uploaded. Try again."
    );
  }
  return answer.picture?.visibility ?? null;
}
