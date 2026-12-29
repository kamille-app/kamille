import {
  addCalendarDays,
  daysBetween,
  weekdayIndex,
} from "@/lib/nutrition/calendar";
import type { ExpenditureConfidence } from "@/lib/nutrition/expenditure";

export type GoalType = "lose" | "maintain" | "gain";
export type ProgramMode = "coached" | "manual";
export type ProteinLevel = "low" | "moderate" | "high" | "extra_high";
export type MacroSplit = "balanced" | "low_fat" | "low_carb" | "keto";

export type MacroTargets = {
  caloriesKcal: number;
  proteinG: number;
  carbsG: number;
  fatG: number;
  fiberG: number;
};

export function sameTargets(left: MacroTargets, right: MacroTargets): boolean {
  return (
    left.caloriesKcal === right.caloriesKcal &&
    Math.abs(left.proteinG - right.proteinG) < 0.05 &&
    Math.abs(left.carbsG - right.carbsG) < 0.05 &&
    Math.abs(left.fatG - right.fatG) < 0.05 &&
    Math.abs(left.fiberG - right.fiberG) < 0.05
  );
}

export const PROTEIN_G_PER_KG: Record<ProteinLevel, number> = {
  low: 1.2,
  moderate: 1.6,
  high: 2,
  extra_high: 2.4,
};

export const FAT_FRACTION: Record<MacroSplit, number> = {
  balanced: 0.3,
  low_fat: 0.2,
  low_carb: 0.45,
  keto: 0.7,
};

export const MAX_LOSS_PCT_PER_WEEK = 1;
export const MAX_GAIN_PCT_PER_WEEK = 0.5;
export const KCAL_PER_KG = 7700;
export const FIBER_G_PER_1000_KCAL = 14;
export const MIN_CALORIES: Record<"female" | "male", number> = {
  female: 1200,
  male: 1500,
};
export const MIN_FAT_G_PER_KG = 0.5;
export const KETO_CARB_CAP_G = 40;
export const CHECK_IN_MIN_PROGRAM_DAYS = 7;
export const CHECK_IN_MIN_LOGGED_DAYS = 5;
export const CHECK_IN_MIN_WEIGH_INS = 2;

export function boundedWeeklyRate(
  goal: GoalType,
  requestedPct: number
): number {
  if (goal === "maintain") {
    return 0;
  }
  const cap = goal === "lose" ? MAX_LOSS_PCT_PER_WEEK : MAX_GAIN_PCT_PER_WEEK;
  if (!Number.isFinite(requestedPct) || requestedPct < 0) {
    return 0;
  }
  return Math.min(requestedPct, cap);
}

type CalorieInput = {
  expenditureKcal: number;
  goal: GoalType;
  ratePctPerWeek: number;
  weightKg: number;
  sex: "female" | "male";
};

function caloriesForRate(input: CalorieInput): number {
  const rate = boundedWeeklyRate(input.goal, input.ratePctPerWeek);
  const weeklyKg = (rate / 100) * Math.max(input.weightKg, 1);
  const dailyDelta = (weeklyKg * KCAL_PER_KG) / 7;
  const signed = input.goal === "lose" ? -dailyDelta : dailyDelta;
  return Math.round(input.expenditureKcal + signed);
}

export function calorieTarget(input: CalorieInput): number {
  return Math.max(MIN_CALORIES[input.sex], caloriesForRate(input));
}

/** Whether the rate would need less than the lowest target there is. */
export function atCalorieFloor(input: CalorieInput): boolean {
  return caloriesForRate(input) < MIN_CALORIES[input.sex];
}

export function fiberTarget(caloriesKcal: number): number {
  return Math.max(0, Math.round((FIBER_G_PER_1000_KCAL * caloriesKcal) / 1000));
}

export function coachedTargets(input: {
  caloriesKcal: number;
  weightKg: number;
  proteinLevel: ProteinLevel;
  macroSplit: MacroSplit;
}): MacroTargets {
  const calories = Math.max(0, Math.round(input.caloriesKcal));
  const weight = Math.max(input.weightKg, 1);
  let proteinG = Math.round(PROTEIN_G_PER_KG[input.proteinLevel] * weight);
  let fatG = Math.max(
    Math.round(MIN_FAT_G_PER_KG * weight),
    Math.round((FAT_FRACTION[input.macroSplit] * calories) / 9)
  );
  const fit = () => proteinG * 4 + fatG * 9;
  if (fit() > calories) {
    const minFat = Math.round(MIN_FAT_G_PER_KG * weight);
    fatG = minFat;
    if (fit() > calories) {
      proteinG = Math.max(0, Math.floor((calories - fatG * 9) / 4));
    }
  }
  let carbsG = Math.max(
    0,
    Math.round((calories - proteinG * 4 - fatG * 9) / 4)
  );
  if (input.macroSplit === "keto" && carbsG > KETO_CARB_CAP_G) {
    const removed = carbsG - KETO_CARB_CAP_G;
    carbsG = KETO_CARB_CAP_G;
    fatG += Math.round((removed * 4) / 9);
  }
  return {
    caloriesKcal: calories,
    proteinG,
    carbsG,
    fatG,
    fiberG: fiberTarget(calories),
  };
}

export function scaleTargets(
  current: MacroTargets,
  caloriesKcal: number
): MacroTargets {
  const calories = Math.max(0, Math.round(caloriesKcal));
  const currentCalories =
    current.proteinG * 4 + current.carbsG * 4 + current.fatG * 9;
  if (currentCalories <= 0) {
    return {
      caloriesKcal: calories,
      proteinG: 0,
      carbsG: 0,
      fatG: 0,
      fiberG: fiberTarget(calories),
    };
  }
  const scale = calories / currentCalories;
  const proteinG = Math.max(0, Math.round(current.proteinG * scale));
  const fatG = Math.max(0, Math.round(current.fatG * scale));
  const carbsG = Math.max(
    0,
    Math.round((calories - proteinG * 4 - fatG * 9) / 4)
  );
  return {
    caloriesKcal: calories,
    proteinG,
    carbsG,
    fatG,
    fiberG: fiberTarget(calories),
  };
}

export function scheduledCheckInDate(
  today: string,
  checkinDayOfWeek: number
): string | null {
  const weekday = weekdayIndex(today);
  const target = ((checkinDayOfWeek % 7) + 7) % 7;
  if (weekday < target) {
    return null;
  }
  return addCalendarDays(today, target - weekday);
}

/**
 * The day the wait before a check-in started, or null when there is no wait.
 *
 * Accepting a check-in writes the new program and then the decision in one
 * transaction, so that program was created at or before the decision. Such a
 * program (or an older one kept through a check-in) has already had its wait,
 * and starting a new one would move the next check-in off the weekday the
 * person picked. A goal or program they change after the decision is created
 * later, and its wait starts on its own first day.
 */
export function checkInWaitStart(input: {
  programStartedOn: string;
  programCreatedAt: Date | null;
  lastDecidedAt: Date | null;
}): string | null {
  if (
    input.programCreatedAt &&
    input.lastDecidedAt &&
    input.programCreatedAt.getTime() <= input.lastDecidedAt.getTime()
  ) {
    return null;
  }
  return input.programStartedOn;
}

/**
 * Whether this week's check-in is due on `today`. `programStartedOn` is the
 * first day of the wait (`checkInWaitStart`); null means the wait is over.
 */
export function isCheckInDue(input: {
  today: string;
  checkinDayOfWeek: number;
  programStartedOn: string | null;
  lastScheduledFor: string | null;
}): { due: boolean; scheduledFor: string | null } {
  const scheduledFor = scheduledCheckInDate(
    input.today,
    input.checkinDayOfWeek
  );
  if (!scheduledFor) {
    return { due: false, scheduledFor: null };
  }
  if (
    input.programStartedOn != null &&
    daysBetween(input.programStartedOn, input.today) < CHECK_IN_MIN_PROGRAM_DAYS
  ) {
    return { due: false, scheduledFor };
  }
  if (
    input.lastScheduledFor &&
    daysBetween(scheduledFor, input.lastScheduledFor) >= 0
  ) {
    return { due: false, scheduledFor };
  }
  return { due: true, scheduledFor };
}

/** The first day from `today` on that a check-in is due. */
export function nextCheckInDate(
  input: Parameters<typeof isCheckInDue>[0]
): string {
  let day = input.today;
  // The wait and the weekday are over within three weeks, whatever they are.
  for (let ahead = 0; ahead < 21; ahead += 1) {
    if (isCheckInDue({ ...input, today: day }).due) {
      break;
    }
    day = addCalendarDays(day, 1);
  }
  return day;
}

export function shouldHoldCheckIn(input: {
  loggedDays: number;
  weighInDays: number;
  confidence: ExpenditureConfidence;
}): boolean {
  return (
    input.loggedDays < CHECK_IN_MIN_LOGGED_DAYS ||
    input.weighInDays < CHECK_IN_MIN_WEIGH_INS ||
    input.confidence !== "updating"
  );
}

export function proposeTargets(input: {
  mode: ProgramMode;
  hold: boolean;
  current: MacroTargets;
  expenditureKcal: number;
  goal: GoalType;
  ratePctPerWeek: number;
  weightKg: number;
  sex: "female" | "male";
  proteinLevel: ProteinLevel;
  macroSplit: MacroSplit;
}): MacroTargets {
  if (input.hold) {
    return input.current;
  }
  const calories = calorieTarget({
    expenditureKcal: input.expenditureKcal,
    goal: input.goal,
    ratePctPerWeek: input.ratePctPerWeek,
    weightKg: input.weightKg,
    sex: input.sex,
  });
  if (input.mode === "manual") {
    return scaleTargets(input.current, calories);
  }
  return coachedTargets({
    caloriesKcal: calories,
    weightKg: input.weightKg,
    proteinLevel: input.proteinLevel,
    macroSplit: input.macroSplit,
  });
}
