import type { LastLogged } from "@/lib/nutrition/amount";

export type MacroTotals = {
  caloriesKcal: number;
  proteinG: number;
  carbsG: number;
  fatG: number;
  fiberG: number;
};

export type FoodServing = {
  label: string;
  gramWeight: number;
  isDefault?: boolean;
};

export type FoodResult = {
  id: string | null;
  source: "usda" | "open_food_facts" | "custom" | "recipe";
  externalId: string | null;
  barcode: string | null;
  name: string;
  brand: string | null;
  caloriesKcal: number;
  proteinG: number;
  carbsG: number;
  fatG: number;
  fiberG: number;
  servings: FoodServing[];
  /** How this account last logged it. Null or absent when it never did. */
  lastLogged?: LastLogged | null;
  /** Millilitres per 100 g for a drink. */
  fluidMlPer100g?: number | null;
};

/** Mirrors RecentQuickAdd in @/lib/nutrition/recents. */
export type QuickAddResult = MacroTotals & {
  name: string;
  volumeMl: number | null;
};

/** Something Add food can log. */
export type AddFoodItem =
  | { kind: "food"; food: FoodResult }
  | { kind: "quick_add"; quickAdd: QuickAddResult };

export type LogEntry = {
  id: string;
  localDate: string;
  loggedHour: number;
  loggedMinute: number;
  entryKind: "food" | "quick_add";
  foodId: string | null;
  foodName: string;
  brand: string | null;
  servingLabel: string | null;
  servingQuantity: number;
  gramWeight: number | null;
  caloriesKcal: number;
  proteinG: number;
  carbsG: number;
  fatG: number;
  fiberG: number;
  /** Drink volume counted toward fluid; null or absent for food. */
  volumeMl?: number | null;
};

/** Mirrors FluidDayView in @/lib/nutrition/service. */
export type FluidDay = {
  unit: "fl_oz" | "ml";
  goalMl: number;
  waterMl: number;
  drinksMl: number;
  totalMl: number;
  water: Array<{
    id: string;
    loggedHour: number;
    loggedMinute: number;
    volumeMl: number;
  }>;
};

export type NutritionProfile = {
  sex: "female" | "male";
  birthYear: number;
  heightCm: number;
  activityLevel: "sedentary" | "light" | "moderate" | "active" | "very_active";
  initialExpenditureKcal: number | null;
  checkinDayOfWeek: number;
  minValidDayKcal: number;
  timelineStartHour: number;
  timelineEndHour: number;
};

export type NutritionGoal = {
  id: string;
  goalType: "lose" | "maintain" | "gain";
  ratePctPerWeek: number;
  targetWeightKg: number | null;
  startedOn: string;
};

export type NutritionProgram = {
  id: string;
  goalId: string;
  mode: "coached" | "manual";
  proteinLevel: "low" | "moderate" | "high" | "extra_high";
  macroSplit: "balanced" | "low_fat" | "low_carb" | "keto";
  targets: MacroTotals;
  effectiveFrom: string;
};

export type DayResponse = {
  date: string;
  profile: NutritionProfile | null;
  goal: NutritionGoal | null;
  program: NutritionProgram | null;
  status: "normal" | "fasting" | "incomplete";
  notes: string | null;
  weightUnit: "kg" | "lbs";
  weighInKg: number | null;
  totals: MacroTotals;
  fluid?: FluidDay;
  entries: LogEntry[];
  /** Meal photos of this day's entries. URLs are Kamille's view route. */
  photos?: MealPhoto[];
  /** Each entry's food picture, by entry id. */
  foodPictures?: Record<string, FoodPicture>;
};

/** Mirrors NutritionWeekDay in @/lib/nutrition/service. */
export type WeekDay = {
  date: string;
  caloriesKcal: number;
  /** What that day was to aim for, not today's plan. */
  targets: MacroTotals | null;
};

export type WeekResponse = { start: string; days: WeekDay[] };

export type FoodPictureCredit = {
  productName: string;
  brand: string | null;
  productUrl: string;
  license: string;
  licenseUrl: string;
};

/** Mirrors FoodPictureView in @/lib/nutrition/food-picture-views. */
export type FoodPicture = {
  key: string;
  name: string;
  choice: "auto" | "picked" | "own" | "none";
  picture: {
    kind: "product" | "own";
    thumbUrl: string;
    url: string;
    width: number | null;
    height: number | null;
    credit: FoodPictureCredit | null;
  } | null;
  saving: boolean;
  looking: boolean;
};

export type FoodPictureCandidate = {
  code: string;
  name: string;
  brand: string | null;
  imageUrl: string;
  productUrl: string;
  likely: boolean;
};

export type MealPhoto = {
  id: string;
  width: number;
  height: number;
  createdAt: string;
  entryIds: string[];
  thumbUrl: string;
  url: string;
};

export type ProfileResponse = {
  profile: NutritionProfile | null;
  goal: NutritionGoal | null;
  program: NutritionProgram | null;
  prefill: {
    weightKg: number | null;
    heightCm: number | null;
    weightUnit: "kg" | "lbs";
  };
};

export type CheckInView = {
  id: string;
  scheduledFor: string;
  status: "pending" | "accepted" | "kept" | "skipped";
  adherenceLoggedDays: number;
  adherenceWeighInDays: number;
  previousExpenditureKcal: number;
  newExpenditureKcal: number;
  trendWeightKg: number | null;
  previousTargets: MacroTotals | null;
  proposedTargets: MacroTotals | null;
  appliedTargets: MacroTotals | null;
  decidedAt: string | null;
  recommendHold: boolean;
};

/** Mirrors GoalProgress in @/lib/nutrition/goal-progress. */
export type GoalProgress = {
  startedOn: string;
  startWeightKg: number | null;
  trendWeightKg: number | null;
  trendOn: string | null;
  ratePctPerWeek: number;
  weeklyChangeKg: number | null;
  estimatedOn: string | null;
  noEstimate:
    | "maintaining"
    | "no_goal_weight"
    | "few_weigh_ins"
    | "reached"
    | "other_side"
    | "moving_away"
    | "calorie_floor"
    | "slow_rate"
    | null;
};

export type PastGoal = {
  goalType: NutritionGoal["goalType"];
  targetWeightKg: number | null;
  startedOn: string;
  endedOn: string;
  startWeightKg: number | null;
  endWeightKg: number | null;
  reached: boolean;
};

export type StrategyResponse = {
  profile: NutritionProfile | null;
  goal: NutritionGoal | null;
  program: NutritionProgram | null;
  weightUnit: "kg" | "lbs";
  referenceWeightKg: number;
  expenditure: {
    caloriesKcal: number;
    staticPriorKcal: number;
    confidence: "calibrating" | "updating" | "holding";
    loggedDaysLast7: number;
    weighInsLast14: number;
    points: Array<{
      date: string;
      intakeKcal: number | null;
      expenditureKcal: number;
      trendKg: number | null;
      included: boolean;
    }>;
  } | null;
  weights: Array<{ date: string; weightKg: number; trendKg: number }>;
  checkIn: CheckInView | null;
  /** Null while a check-in waits. */
  nextCheckInOn: string | null;
  history: CheckInView[];
  goalProgress: GoalProgress | null;
  /** Newest first. */
  pastGoals: PastGoal[];
};

export async function nutritionFetch<T>(
  url: string,
  init?: RequestInit
): Promise<T> {
  const response = await fetch(url, init);
  if (!response.ok) {
    let message = "Request failed";
    try {
      const body = (await response.json()) as { error?: string };
      if (body.error) {
        message = body.error;
      }
    } catch {
      message = "Request failed";
    }
    throw new Error(message);
  }
  return (await response.json()) as T;
}

export function roundGrams(value: number): string {
  return Number.isInteger(value) ? String(value) : value.toFixed(1);
}
