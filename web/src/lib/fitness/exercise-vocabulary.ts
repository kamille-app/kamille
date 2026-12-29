/**
 * Shared vocabulary for the exercise list. Values match Hevy's template
 * fields so an import does not have to drop a tracking type or muscle.
 */

export const EXERCISE_SOURCES = ["catalog", "hevy", "custom"] as const;
export type ExerciseSource = (typeof EXERCISE_SOURCES)[number];

export const EXERCISE_TRACKING_TYPES = [
  "weight_reps",
  "reps_only",
  "bodyweight_reps",
  "bodyweight_assisted_reps",
  "duration",
  "weight_duration",
  "distance_duration",
  "short_distance_weight",
] as const;
export type ExerciseTrackingType = (typeof EXERCISE_TRACKING_TYPES)[number];

export const EXERCISE_MUSCLES = [
  "abdominals",
  "shoulders",
  "biceps",
  "triceps",
  "forearms",
  "quadriceps",
  "hamstrings",
  "calves",
  "glutes",
  "abductors",
  "adductors",
  "lats",
  "upper_back",
  "traps",
  "lower_back",
  "chest",
  "cardio",
  "neck",
  "full_body",
  "other",
] as const;
export type ExerciseMuscle = (typeof EXERCISE_MUSCLES)[number];

export const EXERCISE_EQUIPMENT = [
  "none",
  "barbell",
  "dumbbell",
  "kettlebell",
  "machine",
  "plate",
  "resistance_band",
  "suspension",
  "cable",
  "other",
] as const;
export type ExerciseEquipment = (typeof EXERCISE_EQUIPMENT)[number];

const TRACKING_SET = new Set<string>(EXERCISE_TRACKING_TYPES);
const MUSCLE_SET = new Set<string>(EXERCISE_MUSCLES);
const EQUIPMENT_SET = new Set<string>(EXERCISE_EQUIPMENT);

export const TRACKING_LABELS: Record<ExerciseTrackingType, string> = {
  weight_reps: "Weight and reps",
  reps_only: "Reps",
  bodyweight_reps: "Bodyweight reps",
  bodyweight_assisted_reps: "Assisted bodyweight reps",
  duration: "Duration",
  weight_duration: "Weight and duration",
  distance_duration: "Distance and duration",
  short_distance_weight: "Short distance and weight",
};

export const MUSCLE_LABELS: Record<ExerciseMuscle, string> = {
  abdominals: "Abdominals",
  shoulders: "Shoulders",
  biceps: "Biceps",
  triceps: "Triceps",
  forearms: "Forearms",
  quadriceps: "Quadriceps",
  hamstrings: "Hamstrings",
  calves: "Calves",
  glutes: "Glutes",
  abductors: "Abductors",
  adductors: "Adductors",
  lats: "Lats",
  upper_back: "Upper back",
  traps: "Traps",
  lower_back: "Lower back",
  chest: "Chest",
  cardio: "Cardio",
  neck: "Neck",
  full_body: "Full body",
  other: "Other",
};

export const EQUIPMENT_LABELS: Record<ExerciseEquipment, string> = {
  none: "None",
  barbell: "Barbell",
  dumbbell: "Dumbbell",
  kettlebell: "Kettlebell",
  machine: "Machine",
  plate: "Plate",
  resistance_band: "Band",
  suspension: "Suspension",
  cable: "Cable",
  other: "Other",
};

const MUSCLE_ALIASES: Record<string, ExerciseMuscle> = {
  abdominals: "abdominals",
  abs: "abdominals",
  shoulders: "shoulders",
  shoulder: "shoulders",
  delts: "shoulders",
  biceps: "biceps",
  bicep: "biceps",
  triceps: "triceps",
  tricep: "triceps",
  forearms: "forearms",
  forearm: "forearms",
  quadriceps: "quadriceps",
  quadricep: "quadriceps",
  quads: "quadriceps",
  hamstrings: "hamstrings",
  hamstring: "hamstrings",
  calves: "calves",
  calf: "calves",
  glutes: "glutes",
  glute: "glutes",
  abductors: "abductors",
  abductor: "abductors",
  adductors: "adductors",
  adductor: "adductors",
  lats: "lats",
  lat: "lats",
  upper_back: "upper_back",
  middle_back: "upper_back",
  traps: "traps",
  trap: "traps",
  trapezius: "traps",
  lower_back: "lower_back",
  chest: "chest",
  cardio: "cardio",
  neck: "neck",
  full_body: "full_body",
  fullbody: "full_body",
  other: "other",
};

const TRACKING_ALIASES: Record<string, ExerciseTrackingType> = {
  weight_reps: "weight_reps",
  reps: "reps_only",
  reps_only: "reps_only",
  bodyweight_reps: "bodyweight_reps",
  bodyweight: "bodyweight_reps",
  bodyweight_assisted_reps: "bodyweight_assisted_reps",
  bodyweight_assisted: "bodyweight_assisted_reps",
  assisted_bodyweight: "bodyweight_assisted_reps",
  duration: "duration",
  weight_duration: "weight_duration",
  distance_duration: "distance_duration",
  short_distance_weight: "short_distance_weight",
};

const TITLE_EQUIPMENT: Record<string, ExerciseEquipment> = {
  barbell: "barbell",
  dumbbell: "dumbbell",
  kettlebell: "kettlebell",
  machine: "machine",
  "smith machine": "machine",
  cable: "cable",
  band: "resistance_band",
  "resistance band": "resistance_band",
  plate: "plate",
  suspension: "suspension",
  trx: "suspension",
  bodyweight: "none",
  "body weight": "none",
  "ez bar": "barbell",
  "ez-bar": "barbell",
};

/** Trim, collapse whitespace, and compare case-insensitively. Not a fuzzy match. */
export function normaliseExerciseName(value: string): string {
  return value.normalize("NFKC").trim().replace(/\s+/g, " ").toLowerCase();
}

/** Display form of a logged title: trimmed, internal whitespace collapsed. */
export function displayExerciseName(value: string): string {
  return value.normalize("NFKC").trim().replace(/\s+/g, " ");
}

export const EXERCISE_NAME_MAX = 160;

/** A title that fits the exercises.name check. Blank becomes "Exercise". */
export function storedExerciseName(value: string): string {
  const trimmed = displayExerciseName(value).slice(0, EXERCISE_NAME_MAX).trim();
  return trimmed.length > 0 ? trimmed : "Exercise";
}

export function isExerciseTrackingType(
  value: string
): value is ExerciseTrackingType {
  return TRACKING_SET.has(value);
}

export function isExerciseMuscle(value: string): value is ExerciseMuscle {
  return MUSCLE_SET.has(value);
}

export function isExerciseEquipment(value: string): value is ExerciseEquipment {
  return EQUIPMENT_SET.has(value);
}

/** Unknown Hevy types become weight and reps, which can store both numbers. */
export function mapHevyTrackingType(value: unknown): ExerciseTrackingType {
  if (typeof value !== "string") {
    return "weight_reps";
  }
  const key = value
    .trim()
    .toLowerCase()
    .replace(/[\s-]+/g, "_");
  return TRACKING_ALIASES[key] ?? "weight_reps";
}

/** Unknown muscles become `other` so one bad value does not drop the row. */
export function mapHevyMuscle(value: unknown): ExerciseMuscle {
  if (typeof value !== "string") {
    return "other";
  }
  const key = value
    .trim()
    .toLowerCase()
    .replace(/[\s-]+/g, "_");
  return MUSCLE_ALIASES[key] ?? "other";
}

/**
 * Hevy templates have no equipment field. A trailing "(Cable)" style label
 * is used when it is one of the known labels. Anything else stays empty.
 */
export function equipmentFromHevyTitle(
  title: string
): ExerciseEquipment | null {
  const match = /\(([^)]+)\)\s*$/.exec(title.trim());
  if (!match?.[1]) {
    return null;
  }
  return TITLE_EQUIPMENT[match[1].trim().toLowerCase()] ?? null;
}

/** `%`, `_`, and `\` are wildcards or the escape character in LIKE. */
export function escapeLikePattern(value: string): string {
  return value.replace(/[\\%_]/g, (character) => `\\${character}`);
}
