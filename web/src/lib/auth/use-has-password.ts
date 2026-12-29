import { useQuery } from "@tanstack/react-query";

/**
 * Whether the signed-in account has a password, next to or instead of
 * Google or Apple. False until that is known.
 */
export function useHasPassword(): boolean {
  const { data } = useQuery<{ accounts: Array<{ providerId: string }> }>({
    queryKey: ["userAccounts"],
    queryFn: async () => {
      const response = await fetch("/api/profile/get-accounts");
      if (!response.ok) {
        throw new Error("Failed to fetch accounts");
      }
      return response.json();
    },
    retry: false,
  });
  // Better Auth names a password account "credential" or "email".
  return (
    data?.accounts?.some(
      ({ providerId }) => providerId === "credential" || providerId === "email"
    ) ?? false
  );
}
