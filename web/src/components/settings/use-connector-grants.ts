import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";

export type SignedInApp = {
  id: string;
  clientName: string;
  clientUri: string | null;
  scopes: string[];
  createdAt: string;
  lastUsedAt: string | null;
};

async function readError(response: Response): Promise<string> {
  const text = await response.text();
  if (!text) {
    return "Request failed";
  }
  try {
    const body = JSON.parse(text) as { error?: string };
    return body.error ?? text;
  } catch {
    return text;
  }
}

export function useConnectorGrants() {
  const queryClient = useQueryClient();

  const grantsQuery = useQuery({
    queryKey: ["connector-grants"],
    queryFn: async () => {
      const response = await fetch("/api/oauth/grants");
      if (!response.ok) {
        throw new Error(await readError(response));
      }
      return (await response.json()) as { grants?: SignedInApp[] };
    },
  });

  const revokeGrant = useMutation({
    mutationFn: async (id: string) => {
      const response = await fetch("/api/oauth/grants", {
        method: "DELETE",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ id }),
      });
      if (!response.ok) {
        throw new Error(await readError(response));
      }
      return id;
    },
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["connector-grants"] });
      toast.success("App disconnected");
    },
    onError: (error: Error) => {
      toast.error(error.message);
    },
  });

  return { grantsQuery, revokeGrant };
}
