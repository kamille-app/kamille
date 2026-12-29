import { useMutation, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { nutritionFetch } from "@/components/nutrition/types";

const PLAN_QUERIES = [
  ["nutrition-strategy"],
  ["nutrition-day"],
  ["nutrition-profile"],
] as const;

type PlanChange = {
  url: string;
  method?: "PUT" | "POST";
  body: object;
};

/**
 * Sends a change to the plan and reloads what shows it. `read` runs first, so
 * a number it can't read is said and nothing is sent; null is no change.
 */
export function useSavePlan<Input = void>(options: {
  read: (input: Input) => PlanChange | null;
  saved: string;
  onDone?: () => void;
}) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: async (input: Input) => {
      const change = options.read(input);
      if (!change) {
        return false;
      }
      await nutritionFetch(change.url, {
        method: change.method ?? "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(change.body),
      });
      await Promise.all(
        PLAN_QUERIES.map((queryKey) =>
          queryClient.invalidateQueries({ queryKey })
        )
      );
      return true;
    },
    onSuccess: (changed) => {
      if (changed) {
        toast.success(options.saved);
      }
      options.onDone?.();
    },
    onError: (error: Error) => toast.error(error.message),
  });
}
