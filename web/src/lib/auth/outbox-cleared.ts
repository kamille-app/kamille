import { toast } from "sonner";

/** Says how many saves went with the account. Not which: anyone can be here. */
export function tellOutboxCleared(count: number): void {
  if (count > 0) {
    toast.warning(
      count === 1
        ? "1 entry was still waiting to be sent. It was removed when you were signed out."
        : `${count} entries were still waiting to be sent. They were removed when you were signed out.`,
      { duration: Number.POSITIVE_INFINITY }
    );
  }
}
