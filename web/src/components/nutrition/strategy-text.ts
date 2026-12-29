import type { GoalProgress, NutritionGoal } from "@/components/nutrition/types";
import { formatWeight, kgToLbs, type WeightUnit } from "@/lib/fitness/weight";
import { daysBetween } from "@/lib/nutrition/calendar";
import {
  CHECK_IN_MIN_LOGGED_DAYS,
  CHECK_IN_MIN_WEIGH_INS,
} from "@/lib/nutrition/coaching";

const formatDay = (day: string, options: Intl.DateTimeFormatOptions) =>
  new Date(`${day}T00:00:00Z`).toLocaleDateString("en-US", {
    ...options,
    timeZone: "UTC",
  });

/** "Dec 1", with the year when it isn't this year's. */
export function shortDay(day: string, today: string): string {
  return formatDay(day, {
    month: "short",
    day: "numeric",
    year: day.slice(0, 4) === today.slice(0, 4) ? undefined : "numeric",
  });
}

/** "Mar 7": a date ahead has its year only when it could be taken for another. */
export function estimatedDay(day: string, today: string): string {
  return formatDay(day, {
    month: "short",
    day: "numeric",
    year: daysBetween(today, day) > 300 ? "numeric" : undefined,
  });
}

/** "Monday, in 4 days"; a day over a week away has its date too. */
export function checkInDay(day: string, today: string): string {
  const days = daysBetween(today, day);
  const weekday = formatDay(day, { weekday: "long" });
  if (days <= 0) {
    return "today";
  }
  if (days === 1) {
    return `${weekday}, tomorrow`;
  }
  return days < 7
    ? `${weekday}, in ${days} days`
    : `${weekday}, ${formatDay(day, { month: "short", day: "numeric" })}, in ${days} days`;
}

export const plural = (count: number, word: string) =>
  `${count} ${word}${count === 1 ? "" : "s"}`;

/** What the next check-in has to go on, as `shouldHoldCheckIn` sees it. */
export function checkInData(expenditure: {
  confidence: "calibrating" | "updating" | "holding";
  loggedDaysLast7: number;
  weighInsLast14: number;
}): string {
  const { confidence, loggedDaysLast7, weighInsLast14 } = expenditure;
  const have = `${loggedDaysLast7} of 7 days logged, ${plural(weighInsLast14, "weigh-in")} in 14 days.`;
  if (
    loggedDaysLast7 < CHECK_IN_MIN_LOGGED_DAYS ||
    weighInsLast14 < CHECK_IN_MIN_WEIGH_INS
  ) {
    return `${have} An update needs ${CHECK_IN_MIN_LOGGED_DAYS} days and ${plural(CHECK_IN_MIN_WEIGH_INS, "weigh-in")}.`;
  }
  return confidence === "calibrating"
    ? `${have} Your targets can update once two weeks are in.`
    : `${have} Enough to update your targets.`;
}

export const unitWeight = (weightKg: number, unit: WeightUnit) =>
  unit === "lbs" ? (kgToLbs(weightKg) ?? 0) : weightKg;

/** "76 kg", "167.5 lbs": a goal weight is a round number to its owner. */
export const goalWeight = (weightKg: number, unit: WeightUnit) =>
  formatWeight(weightKg, unit).replace(".0 ", " ");

const GOAL_NAMES = {
  lose: "Lose",
  maintain: "Maintain",
  gain: "Gain",
} as const;

/** "Lose to 76 kg", or "Lose weight" when there is no goal weight. */
export function goalName(
  goalType: NutritionGoal["goalType"],
  targetWeightKg: number | null,
  unit: WeightUnit
): string {
  const name = GOAL_NAMES[goalType];
  if (targetWeightKg === null) {
    return `${name} weight`;
  }
  const word = goalType === "maintain" ? "at" : "to";
  return `${name} ${word} ${goalWeight(targetWeightKg, unit)}`;
}

/** "−0.3 kg": with a sign, as it is a change. */
export function weightChange(changeKg: number, unit: WeightUnit): string {
  const amount = formatWeight(Math.abs(changeKg), unit);
  return `${changeKg < 0 ? "−" : "+"}${amount}`;
}

/** Said in place of the estimated date. */
export function noEstimateText(
  progress: GoalProgress,
  goalType: NutritionGoal["goalType"],
  unit: WeightUnit
): string | null {
  switch (progress.noEstimate) {
    case "no_goal_weight":
      return "Add a goal weight to see how far along you are and an estimated date.";
    case "few_weigh_ins":
      return `An estimated date needs ${plural(CHECK_IN_MIN_WEIGH_INS, "weigh-in")} in the last 14 days.`;
    case "reached":
      return progress.weeklyChangeKg
        ? `You've reached your goal weight. Your plan still aims for ${weightChange(progress.weeklyChangeKg, unit)} a week until you change the goal.`
        : "You've reached your goal weight.";
    case "other_side":
      return `Your trend weight was already ${goalType === "lose" ? "below" : "above"} this goal weight when the goal started.`;
    case "moving_away":
      return `Your trend weight has gone ${goalType === "lose" ? "up" : "down"} lately, so there's no estimated date for now.`;
    case "calorie_floor":
      return "This rate would need fewer calories than the lowest target Kamille sets, so it may take longer. That's why there's no estimated date.";
    case "slow_rate":
      return "The planned rate is too low for an estimated date.";
    default:
      return null;
  }
}
