import { apiUrl } from "@/lib/http/api";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Info, Loader2 } from "lucide-react";
import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";

type ConnectDialogProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  providerSlug: string;
  providerName: string;
  authType: string;
};

export function ConnectDialog({
  open,
  onOpenChange,
  providerSlug,
  providerName,
  authType,
}: ConnectDialogProps) {
  const [apiKey, setApiKey] = useState("");
  const [isLoading, setIsLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const queryClient = useQueryClient();

  const handleConnect = async () => {
    if (authType === "api_key" && !apiKey.trim()) {
      setError("API key is required");
      return;
    }

    setIsLoading(true);
    setError(null);

    try {
      if (authType === "api_key") {
        // Hevy API key flow
        const response = await fetch(
          `/api/integrations/${providerSlug}/connect`,
          {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ apiKey: apiKey.trim() }),
          }
        );

        if (!response.ok) {
          const data = await response.json();
          throw new Error(data.error || "Failed to connect");
        }

        // Refresh accounts
        await queryClient.invalidateQueries({
          queryKey: ["integrations", "accounts"],
        });
        onOpenChange(false);
        setApiKey("");
      } else if (authType === "oauth") {
        // Strava OAuth flow - redirect immediately
        onOpenChange(false);
        window.location.href = apiUrl(
          `/api/integrations/${providerSlug}/connect`
        );
        return; // Return immediately since we're redirecting
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to connect");
    } finally {
      setIsLoading(false);
    }
  };

  return (
    <Dialog onOpenChange={onOpenChange} open={open}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Connect {providerName}</DialogTitle>
          <DialogDescription>
            Connect your {providerName} account to sync data with Kamille.
            {providerSlug === "hevy"
              ? " Workouts you finish in Kamille are sent to Hevy. You can turn that off in Fitness settings."
              : ""}
          </DialogDescription>
        </DialogHeader>

        {authType === "api_key" ? (
          <div className="space-y-4">
            <div>
              <Label htmlFor="apiKey">API Key</Label>
              <Input
                className="mt-1"
                id="apiKey"
                onChange={(e) => setApiKey(e.target.value)}
                placeholder="Enter your API key"
                type="password"
                value={apiKey}
              />
            </div>
            <div className="flex items-start gap-3 rounded-lg border bg-muted/50 p-4">
              <Info className="mt-0.5 h-5 w-5 shrink-0 text-muted-foreground" />
              <div className="text-muted-foreground text-sm">
                You can find your API key in your {providerName} settings. It
                will be encrypted and stored securely.
              </div>
            </div>
            {error && (
              <div className="rounded-lg border border-destructive bg-destructive/10 p-3">
                <p className="text-destructive text-sm" role="alert">
                  {error}
                </p>
              </div>
            )}
          </div>
        ) : (
          <div className="flex items-start gap-3 rounded-lg border bg-muted/50 p-4">
            <Info className="mt-0.5 h-5 w-5 shrink-0 text-muted-foreground" />
            <div className="text-muted-foreground text-sm">
              You'll be redirected to {providerName} to authorize access to your
              account.
            </div>
          </div>
        )}

        <DialogFooter>
          <Button
            disabled={isLoading}
            onClick={() => onOpenChange(false)}
            variant="outline"
          >
            Cancel
          </Button>
          <Button disabled={isLoading} onClick={handleConnect}>
            {isLoading ? (
              <>
                <Loader2 className="mr-2 h-4 w-4 animate-spin" />
                Connecting...
              </>
            ) : (
              "Connect"
            )}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
