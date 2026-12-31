import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import { authQueryOptions } from "@/lib/auth/queries";
import { useAuth } from "@/lib/auth/use-auth";

/** Says on every page of the demo why nothing can be changed. */
export function DemoNotice() {
  const { signOut } = useAuth();
  const { data: account } = useQuery(authQueryOptions());
  const [leaving, setLeaving] = useState(false);
  if (!account?.demo) return null;
  const leave = async () => {
    setLeaving(true);
    await signOut().catch(() => setLeaving(false));
  };
  return (
    <div
      // On wide screens it shares the row with the page controls at the right.
      className="mb-4 flex flex-wrap items-center justify-between gap-x-4 gap-y-2 rounded-2xl border bg-muted px-4 py-2 text-sm lg:mr-[27rem]"
      role="status"
    >
      <p>
        <strong className="font-semibold">This is a demo.</strong> Nothing you
        change is saved.
      </p>
      <Button
        disabled={leaving}
        onClick={leave}
        size="sm"
        type="button"
        variant="outline"
      >
        Leave the demo
      </Button>
    </div>
  );
}
