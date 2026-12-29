import type { LengthUnit } from "@/lib/fitness/length";
import { fromCanonicalLength, toCanonicalLength } from "@/lib/fitness/length";
import type { WeightUnit } from "@/lib/fitness/weight";
import { kgToLbs, lbsToKg } from "@/lib/fitness/weight";

export const MAX_PROGRESS_PHOTOS = 6;
export const MAX_PROGRESS_MEASUREMENTS = 20;

export type MeasurementKind = "weight" | "length" | "custom";

export type ProgressMeasurementInput = {
  name: string;
  kind: MeasurementKind;
  value: number;
  unit: string;
};

export type CanonicalMeasurement = {
  name: string;
  kind: MeasurementKind;
  value: string;
  unit: string;
};

function roundCanonical(value: number): string {
  return value.toFixed(2);
}

export function toCanonicalMeasurement(
  measurement: ProgressMeasurementInput
): CanonicalMeasurement {
  const name = measurement.name.trim();

  if (measurement.kind === "weight") {
    if (measurement.unit !== "kg" && measurement.unit !== "lbs") {
      throw new Error("Weight measurements must use kg or lbs");
    }
    const kilograms =
      measurement.unit === "lbs"
        ? lbsToKg(measurement.value)
        : measurement.value;
    if (kilograms === null || !Number.isFinite(kilograms)) {
      throw new Error("Invalid weight");
    }
    return {
      name,
      kind: "weight",
      value: roundCanonical(kilograms),
      unit: "kg",
    };
  }

  if (measurement.kind === "length") {
    if (measurement.unit !== "cm" && measurement.unit !== "in") {
      throw new Error("Length measurements must use cm or in");
    }
    return {
      name,
      kind: "length",
      value: roundCanonical(
        toCanonicalLength(measurement.value, measurement.unit)
      ),
      unit: "cm",
    };
  }

  return {
    name,
    kind: "custom",
    value: roundCanonical(measurement.value),
    unit: measurement.unit.trim(),
  };
}

export function displayMeasurement(
  measurement: {
    kind: MeasurementKind;
    value: string;
    unit: string;
  },
  weightUnit: WeightUnit
): { displayValue: string; displayUnit: string } {
  const numericValue = Number.parseFloat(measurement.value);
  if (Number.isNaN(numericValue)) {
    return { displayValue: measurement.value, displayUnit: measurement.unit };
  }

  if (measurement.kind === "weight") {
    const display =
      weightUnit === "lbs"
        ? (kgToLbs(numericValue) ?? numericValue)
        : numericValue;
    return {
      displayValue: display.toFixed(1),
      displayUnit: weightUnit,
    };
  }

  if (measurement.kind === "length") {
    const lengthUnit: LengthUnit = weightUnit === "lbs" ? "in" : "cm";
    return {
      displayValue: fromCanonicalLength(numericValue, lengthUnit).toFixed(1),
      displayUnit: lengthUnit,
    };
  }

  return {
    displayValue: numericValue.toFixed(1),
    displayUnit: measurement.unit,
  };
}
