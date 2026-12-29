import { body } from "@/lib/validation";

export const updateFitnessPreferencesSchema = body({
  "fitnessWeightUnit?": "'kg' | 'lbs'",
  "fitnessDistanceUnit?": "'km' | 'mi'",
  "fitnessElevationUnit?": "'m' | 'ft'",
  "fitnessRestSeconds?": "15 <= number.integer <= 900",
});
