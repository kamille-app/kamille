import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import authClient from "@/lib/auth/auth-client";
import { useAuth } from "@/lib/auth/use-auth";

/** Opens the read-only demo account, on servers that offer one. */
export function TryDemo() {
  const { user, isLoading } = useAuth();
  const [entering, setEntering] = useState(false);
  const { data: available } = useQuery({
    queryKey: ["demo"],
    enabled: !isLoading && !user,
    retry: false,
    staleTime: Number.POSITIVE_INFINITY,
    queryFn: async () => {
      const response = await fetch("/api/auth/demo");
      const body = await response.json().catch(() => null);
      return response.ok && body?.available === true;
    },
  });
  if (user || !available) return null;

  const enter = async () => {
    setEntering(true);
    const { error } = await authClient.enterDemo();
    if (error) {
      setEntering(false);
      toast.error("Could not open the demo", { description: error.message });
      return;
    }
    // Start afresh, as nothing of a signed-out page belongs to the account.
    window.location.assign("/dashboard");
  };
  return (
    <div className="flex flex-col items-center gap-2 px-3 pt-8 text-center">
      <Button
        disabled={entering}
        onClick={enter}
        type="button"
        variant="outline"
      >
        {entering ? "Opening the demo…" : "Try the demo"}
      </Button>
      <p className="text-muted-foreground text-sm">
        A made-up account in the real app. No sign-up.
      </p>
    </div>
  );
}
