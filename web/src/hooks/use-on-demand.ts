import { useEffect, useState } from "react";
import { toast } from "sonner";
import { notLoadedText, type OnDemand } from "@/lib/on-demand";

/**
 * The code of a sheet or dialog on a signed-in page, once it is first `open`.
 * When it does not load, a message says so and `open` turns
 * off again. The page
 * stays as it is and never reloads, because someone may be typing in it.
 */
export function useOnDemand<T>(
  part: OnDemand<T>,
  open: boolean,
  onOpenChange: (open: boolean) => void
): T | null {
  const [loaded, setLoaded] = useState(() => part.loaded);
  useEffect(() => {
    if (!open || loaded !== null) return;
    let current = true;
    part.load().then(
      (value) => {
        if (current) setLoaded(() => value);
      },
      (error: unknown) => {
        if (!current) return;
        toast.error(notLoadedText(error), { id: "not-loaded" });
        onOpenChange(false);
      }
    );
    return () => {
      current = false;
    };
  }, [part, open, loaded, onOpenChange]);
  // Another part of the page can have loaded it in the meantime.
  return loaded ?? part.loaded;
}
