/**
 * Turn a free-exercise-db row into a Kamille catalog exercise.
 * Names follow the "Movement (Equipment)" style. The original name is kept
 * as a search alias. Images are never copied.
 */

import { catalogExerciseId } from "@/lib/fitness/exercise-ids";
import type {
  ExerciseEquipment,
  ExerciseMuscle,
  ExerciseTrackingType,
} from "@/lib/fitness/exercise-vocabulary";

export type FreeExercise = {
  id?: unknown;
  name?: unknown;
  equipment?: unknown;
  category?: unknown;
  primaryMuscles?: unknown;
  secondaryMuscles?: unknown;
  instructions?: unknown;
};

export type CatalogExercise = {
  id: string;
  externalId: string;
  name: string;
  aliases: string[];
  trackingType: ExerciseTrackingType;
  equipment: ExerciseEquipment | null;
  primaryMuscles: ExerciseMuscle[];
  secondaryMuscles: ExerciseMuscle[];
  instructions: string;
};

export type OmittedExercise = {
  externalId: string;
  name: string;
  reason: string;
};

type EquipmentChoice = {
  equipment: ExerciseEquipment;
  label: string | null;
  tokens: string[];
};

const FIELD_EQUIPMENT: Record<string, EquipmentChoice> = {
  barbell: {
    equipment: "barbell",
    label: "Barbell",
    tokens: ["barbells", "barbell", "bb"],
  },
  dumbbell: {
    equipment: "dumbbell",
    label: "Dumbbell",
    tokens: ["dumbbells", "dumbbell", "db"],
  },
  cable: { equipment: "cable", label: "Cable", tokens: ["cables", "cable"] },
  machine: {
    equipment: "machine",
    label: "Machine",
    tokens: ["machines", "machine"],
  },
  kettlebells: {
    equipment: "kettlebell",
    label: "Kettlebell",
    tokens: ["kettlebells", "kettlebell"],
  },
  bands: {
    equipment: "resistance_band",
    label: "Band",
    tokens: ["resistance bands", "resistance band", "bands", "band"],
  },
  "body only": { equipment: "none", label: null, tokens: [] },
  "e-z curl bar": {
    equipment: "barbell",
    label: "EZ Bar",
    tokens: [
      "e-z curl bar",
      "ez curl bar",
      "e-z bar",
      "ez-bar",
      "ez bar",
      "barbells",
      "barbell",
    ],
  },
  "medicine ball": { equipment: "other", label: null, tokens: [] },
  "exercise ball": { equipment: "other", label: null, tokens: [] },
  other: { equipment: "other", label: null, tokens: [] },
};

const NAME_HINTS: Array<EquipmentChoice & { pattern: RegExp }> = [
  {
    pattern: /\bcables?\b/i,
    equipment: "cable",
    label: "Cable",
    tokens: ["cables", "cable"],
  },
  {
    pattern: /\bdumbbells?\b/i,
    equipment: "dumbbell",
    label: "Dumbbell",
    tokens: ["dumbbells", "dumbbell"],
  },
  {
    pattern: /\bkettlebells?\b/i,
    equipment: "kettlebell",
    label: "Kettlebell",
    tokens: ["kettlebells", "kettlebell"],
  },
  {
    pattern: /\bbarbells?\b|\baxle\b/i,
    equipment: "barbell",
    label: "Barbell",
    tokens: ["barbells", "barbell"],
  },
  {
    pattern: /\bbands?\b/i,
    equipment: "resistance_band",
    label: "Band",
    tokens: ["bands", "band"],
  },
  {
    pattern: /\bplates?\b/i,
    equipment: "plate",
    label: "Plate",
    tokens: ["plates", "plate"],
  },
  {
    pattern: /\bsuspension\b|\btrx\b/i,
    equipment: "suspension",
    label: "Suspension",
    tokens: ["suspension", "trx"],
  },
  {
    pattern: /\bmachines?\b/i,
    equipment: "machine",
    label: "Machine",
    tokens: ["machines", "machine"],
  },
];

const MUSCLE_MAP: Record<string, ExerciseMuscle> = {
  abdominals: "abdominals",
  shoulders: "shoulders",
  biceps: "biceps",
  triceps: "triceps",
  forearms: "forearms",
  quadriceps: "quadriceps",
  hamstrings: "hamstrings",
  calves: "calves",
  glutes: "glutes",
  abductors: "abductors",
  adductors: "adductors",
  lats: "lats",
  "middle back": "upper_back",
  traps: "traps",
  "lower back": "lower_back",
  chest: "chest",
  neck: "neck",
};

export function omitReason(entry: FreeExercise): string | null {
  const name = text(entry.name);
  const equipment = text(entry.equipment).toLowerCase();
  if (equipment === "foam roll" || /\bSMR\b/i.test(name)) {
    return "Self-myofascial release is not logged as a workout set";
  }
  return null;
}

export function normaliseCatalogEntry(
  entry: FreeExercise,
  extraAliases: readonly string[] = []
): CatalogExercise | null {
  if (omitReason(entry)) {
    return null;
  }
  const externalId = text(entry.id);
  const original = text(entry.name);
  if (!externalId || !original) {
    return null;
  }
  const choice = refineEquipment(
    chooseEquipment(text(entry.equipment), original),
    original
  );
  const movement = stripEquipment(original, choice.tokens);
  const name = choice.label ? `${movement} (${choice.label})` : movement;
  const aliases = uniqueAliases(name, [original, ...extraAliases]);
  const primary = muscles(entry.primaryMuscles);
  const secondary = muscles(entry.secondaryMuscles).filter(
    (muscle) => !primary.includes(muscle)
  );
  return {
    id: catalogExerciseId(externalId),
    externalId,
    name,
    aliases,
    trackingType: trackingType(entry, choice.equipment, original),
    equipment: choice.equipment,
    primaryMuscles: primary,
    secondaryMuscles: secondary,
    instructions: instructions(entry.instructions),
  };
}

function chooseEquipment(field: string, name: string): EquipmentChoice {
  const known = FIELD_EQUIPMENT[field.toLowerCase()];
  if (known && known.equipment !== "other") {
    return known;
  }
  if (field.toLowerCase() === "other" || !known) {
    for (const hint of NAME_HINTS) {
      if (hint.pattern.test(name)) {
        return hint;
      }
    }
  }
  return known ?? { equipment: "other", label: null, tokens: [] };
}

function refineEquipment(
  choice: EquipmentChoice,
  name: string
): EquipmentChoice {
  if (/e-?z[\s-]?bar/i.test(name)) {
    return {
      equipment: "barbell",
      label: "EZ Bar",
      tokens: [
        "e-z curl bar",
        "ez curl bar",
        "e-z bar",
        "ez-bar",
        "ez bar",
        "barbells",
        "barbell",
        "bb",
      ],
    };
  }
  return choice;
}

function stripEquipment(name: string, tokens: readonly string[]): string {
  let result = name;
  const sorted = [...tokens].sort((a, b) => b.length - a.length);
  for (const token of sorted) {
    const escaped = token.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    result = result.replace(new RegExp(escaped, "ig"), " ");
  }
  const tidied = tidy(result);
  return tidied || tidy(name);
}

function tidy(name: string): string {
  return name
    .replace(/(\w)-\s+/g, "$1 ")
    .replace(/\s+/g, " ")
    .replace(/\s+-\s+(with|using)\b\s*$/i, "")
    .replace(/\b(with|using)\s*$/i, "")
    .replace(/\s+-\s*$/g, "")
    .replace(/^\s*-\s*/g, "")
    .replace(/[\s,/-]+$/g, "")
    .replace(/^[\s,/-]+/g, "")
    .replace(/\s{2,}/g, " ")
    .trim();
}

function trackingType(
  entry: FreeExercise,
  equipment: ExerciseEquipment,
  name: string
): ExerciseTrackingType {
  const category = text(entry.category).toLowerCase();
  const lower = name.toLowerCase();
  if (category === "stretching" || /\bstretch\b/.test(lower)) {
    return "duration";
  }
  if (/\b(plank|dead hang|wall sit)\b/.test(lower)) {
    return "duration";
  }
  if (/farmer|yoke|\bsled\b|prowler/.test(lower)) {
    return "short_distance_weight";
  }
  if (category === "cardio") {
    if (/burpee|jumping jack/.test(lower)) {
      return "bodyweight_reps";
    }
    if (/rope jump|shadow box/.test(lower)) {
      return "duration";
    }
    return "distance_duration";
  }
  if (/\bassisted\b/.test(lower)) {
    return "bodyweight_assisted_reps";
  }
  if (equipment === "none") {
    return /\bweighted\b/.test(lower) ? "weight_reps" : "bodyweight_reps";
  }
  if (equipment === "resistance_band") {
    return "reps_only";
  }
  return "weight_reps";
}

function muscles(value: unknown): ExerciseMuscle[] {
  if (!Array.isArray(value)) {
    return [];
  }
  const result: ExerciseMuscle[] = [];
  for (const entry of value) {
    if (typeof entry !== "string") {
      continue;
    }
    const muscle = MUSCLE_MAP[entry.trim().toLowerCase()];
    if (muscle && !result.includes(muscle)) {
      result.push(muscle);
    }
  }
  return result;
}

function instructions(value: unknown): string {
  if (!Array.isArray(value)) {
    return "";
  }
  return value
    .filter((step): step is string => typeof step === "string")
    .map((step) => step.trim())
    .filter((step) => step.length > 0)
    .join("\n");
}

function uniqueAliases(name: string, aliases: readonly string[]): string[] {
  const seen = new Set<string>([name.toLowerCase()]);
  const result: string[] = [];
  for (const alias of aliases) {
    const trimmed = alias.trim().replace(/\s+/g, " ");
    const key = trimmed.toLowerCase();
    if (!trimmed || seen.has(key)) {
      continue;
    }
    seen.add(key);
    result.push(trimmed);
  }
  return result;
}

function text(value: unknown): string {
  return typeof value === "string" ? value.trim() : "";
}
