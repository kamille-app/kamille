/**
 * The plan that was in force on a day. Each change of plan is a new row with
 * the day it starts, so the last one that had started by then counts. On a
 * day two were saved, the later one does. A day before the first plan is
 * measured against that first one.
 *
 * `plans` are in the order they started.
 */
export function planInForce<Plan extends { effectiveFrom: string }>(
  plans: readonly Plan[],
  day: string
): Plan | null {
  const started = plans.filter((plan) => plan.effectiveFrom <= day);
  return started.at(-1) ?? plans[0] ?? null;
}
