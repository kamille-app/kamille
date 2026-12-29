import { useProvider } from "@/lib/integrations/availability";
import { useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { toast } from "sonner";
import { SettingsRow } from "@/components/settings/SettingsRow";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { sendWorkoutsEnabled } from "@/integrations/hevy/settings";
import { useFitnessAccounts } from "./use-fitness-accounts";

const CONTROL_ID = "hevy-send-workouts";

/**
 * "Send workouts to Hevy". The choice is kept on the Hevy connection, so
 * without one the row offers to connect instead.
 */
export function HevySendSetting() {
  const { accounts, isError, refetch } = useFitnessAccounts();
  if (!useProvider("hevy")) return null;
  const hevy = accounts?.find((account) => account.providerSlug === "hevy");
  const enabled = sendWorkoutsEnabled(hevy?.settings);

  let control = (
    <span className="text-muted-foreground text-sm" id={CONTROL_ID}>
      Loading…
    </span>
  );
  if (hevy?.status === "connected") {
    control = <HevySendSwitch enabled={enabled} key={enabled ? "on" : "off"} />;
  } else if (accounts) {
    control = (
      <Button asChild size="sm" variant="outline">
        <Link hash="hevy" id={CONTROL_ID} to="/dashboard/integrations">
          {hevy?.status === "error" ? "Reconnect Hevy" : "Connect Hevy"}
        </Link>
      </Button>
    );
  } else if (isError) {
    control = (
      <Button
        id={CONTROL_ID}
        onClick={() => void refetch()}
        size="sm"
        type="button"
        variant="outline"
      >
        Try again
      </Button>
    );
  }

  return (
    <SettingsRow
      controlId={CONTROL_ID}
      description={
        isError && !accounts
          ? "Couldn't load this setting."
          : "Finished workouts are copied to your Hevy account."
      }
      label="Send workouts to Hevy"
    >
      {control}
    </SettingsRow>
  );
}

function HevySendSwitch({ enabled }: { enabled: boolean }) {
  const queryClient = useQueryClient();
  const [on, setOn] = useState(enabled);
  const [pending, setPending] = useState(false);

  async function change(next: boolean) {
    setOn(next);
    setPending(true);
    try {
      const response = await fetch("/api/integrations/hevy/settings", {
        method: "PATCH",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ sendWorkouts: next }),
      });
      if (!response.ok) {
        setOn(!next);
        toast.error("Couldn't update Hevy");
        return;
      }
      await queryClient.invalidateQueries({
        queryKey: ["integrations", "accounts"],
      });
    } catch {
      setOn(!next);
      toast.error("Couldn't update Hevy");
    } finally {
      setPending(false);
    }
  }

  return (
    <Switch
      checked={on}
      disabled={pending}
      id={CONTROL_ID}
      onCheckedChange={(next) => void change(next)}
    />
  );
}
