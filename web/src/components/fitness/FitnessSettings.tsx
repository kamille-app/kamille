import { useQuery, useMutation, useQueryClient } from "@tanstack/react-query";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { SettingsRow, SettingsRows } from "@/components/settings/SettingsRow";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { HevySendSetting } from "@/components/fitness/HevySendSetting";
import { UnitsNotice } from "@/components/fitness/UnitsNotice";
import { toast } from "sonner";
import type { DistanceUnit } from "@/lib/fitness/distance";
import type { ElevationUnit } from "@/lib/fitness/elevation";
import {
  fitnessPreferencesQuery,
  type FitnessPreferences,
} from "@/lib/fitness/use-fitness-preferences";
import type { WeightUnit } from "@/lib/fitness/weight";

export function FitnessSettings() {
  const queryClient = useQueryClient();

  // Fetch current preferences
  const { data: preferences, isLoading } = useQuery({
    ...fitnessPreferencesQuery,
    staleTime: 0,
  });

  // Update preferences mutation
  const updateMutation = useMutation({
    mutationFn: async (patch: Partial<FitnessPreferences>) => {
      const res = await fetch("/api/fitness/preferences", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(patch),
      });
      if (!res.ok) {
        throw new Error("Failed to update preferences");
      }
    },
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["fitness-preferences"] });
      queryClient.invalidateQueries({ queryKey: ["fitness"] }); // Invalidate fitness data to refresh displays
      toast.success("Preferences updated");
    },
    onError: (error) => {
      toast.error(`Failed to update preferences: ${error.message}`);
    },
  });

  // Empty shows the placeholder: "kg" would look like the person's choice.
  const currentUnit = preferences?.fitnessWeightUnit ?? "";
  const currentDistanceUnit = preferences?.fitnessDistanceUnit ?? "";
  const currentElevationUnit = preferences?.fitnessElevationUnit ?? "";
  const placeholder = isLoading ? "Loading…" : "Not loaded";

  return (
    <Card>
      <CardHeader>
        <CardTitle>Fitness Settings</CardTitle>
        <CardDescription>
          Your units, and what Kamille sends to Hevy
        </CardDescription>
      </CardHeader>
      <CardContent>
        {preferences ? null : <UnitsNotice so="" />}
        <SettingsRows>
          <SettingsRow
            controlId="fitness-weight-unit"
            description="Choose how weights are displayed throughout the fitness dashboard"
            label="Weight unit"
          >
            <Select
              disabled={isLoading || updateMutation.isPending}
              onValueChange={(value) => {
                updateMutation.mutate({
                  fitnessWeightUnit: value as WeightUnit,
                });
              }}
              value={currentUnit}
            >
              <SelectTrigger className="w-[200px]" id="fitness-weight-unit">
                <SelectValue placeholder={placeholder} />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="kg">Kilograms (kg)</SelectItem>
                <SelectItem value="lbs">Pounds (lbs)</SelectItem>
              </SelectContent>
            </Select>
          </SettingsRow>
          <SettingsRow
            controlId="fitness-distance-unit"
            description="Choose how distance is displayed on activities"
            label="Distance unit"
          >
            <Select
              disabled={isLoading || updateMutation.isPending}
              onValueChange={(value) => {
                updateMutation.mutate({
                  fitnessDistanceUnit: value as DistanceUnit,
                });
              }}
              value={currentDistanceUnit}
            >
              <SelectTrigger className="w-[200px]" id="fitness-distance-unit">
                <SelectValue placeholder={placeholder} />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="km">Kilometers (km)</SelectItem>
                <SelectItem value="mi">Miles (mi)</SelectItem>
              </SelectContent>
            </Select>
          </SettingsRow>
          <SettingsRow
            controlId="fitness-elevation-unit"
            description="Choose how elevation gain is displayed on activities"
            label="Elevation unit"
          >
            <Select
              disabled={isLoading || updateMutation.isPending}
              onValueChange={(value) => {
                updateMutation.mutate({
                  fitnessElevationUnit: value as ElevationUnit,
                });
              }}
              value={currentElevationUnit}
            >
              <SelectTrigger className="w-[200px]" id="fitness-elevation-unit">
                <SelectValue placeholder={placeholder} />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="m">Meters (m)</SelectItem>
                <SelectItem value="ft">Feet (ft)</SelectItem>
              </SelectContent>
            </Select>
          </SettingsRow>
          <HevySendSetting />
        </SettingsRows>
      </CardContent>
    </Card>
  );
}
