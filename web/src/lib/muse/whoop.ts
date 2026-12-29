const KJ_PER_KCAL = 4.184;

const SLEEP_NEEDED_MINUTES = {
  baseline_milli: "baselineMin",
  need_from_sleep_debt_milli: "sleepDebtMin",
  need_from_recent_strain_milli: "recentStrainMin",
  need_from_recent_nap_milli: "recentNapMin",
} as const;

export type WhoopSleepNeeded = {
  baselineMin: number | null;
  sleepDebtMin: number | null;
  recentStrainMin: number | null;
  recentNapMin: number | null;
};

export type WhoopNapView = {
  start: string;
  end: string | null;
  performance: number | null;
  state: string | null;
};

export type WhoopWorkoutView = {
  sport: string;
  start: string;
  end: string | null;
  strain: number | null;
  avgHr: number | null;
  maxHr: number | null;
  energyKj: number | null;
  caloriesBurnedKcal: number | null;
  distanceM: number | null;
  state: string | null;
};

export type WhoopDaySummary = {
  date: string;
  recoveryScore: number | null;
  recoveryState: string | null;
  hrvMs: number | null;
  restingHr: number | null;
  strain: number | null;
  energyKj: number | null;
  caloriesBurnedKcal: number | null;
  avgHr: number | null;
  maxHr: number | null;
  steps: number | null;
  sleepStart: string | null;
  sleepEnd: string | null;
  timeAsleepMin: number | null;
  timeInBedMin: number | null;
  sleepPerformance: number | null;
  sleepEfficiency: number | null;
  sleepConsistency: number | null;
  napCount: number;
  workoutCount: number;
};

export type WhoopDayDetail = WhoopDaySummary & {
  cycleStart: string | null;
  cycleEnd: string | null;
  timezoneOffset: string;
  strainState: string;
  sleepState: string | null;
  respiratoryRate: number | null;
  disturbanceCount: number | null;
  sleepCycleCount: number | null;
  awakeMin: number | null;
  lightMin: number | null;
  slowWaveMin: number | null;
  remMin: number | null;
  noDataMin: number | null;
  sleepNeeded: WhoopSleepNeeded | null;
  spo2: number | null;
  skinTempC: number | null;
  calibrating: boolean | null;
  naps: WhoopNapView[];
  workouts: WhoopWorkoutView[];
};

export type WhoopAverages = {
  recoveryScore: number | null;
  hrvMs: number | null;
  restingHr: number | null;
  strain: number | null;
  timeAsleepMin: number | null;
  steps: number | null;
  caloriesBurnedKcal: number | null;
};

export type WhoopCycleNumbers = {
  localDate: string;
  startTime: string | null;
  endTime: string | null;
  timezoneOffset: string;
  strainState: string;
  strain: number | null;
  kilojoule: number | null;
  avgHr: number | null;
  maxHr: number | null;
  stepCount: number | null;
  sleepState: string | null;
  sleepStart: string | null;
  sleepEnd: string | null;
  performance: number | null;
  consistency: number | null;
  efficiency: number | null;
  respiratoryRate: number | null;
  inBedMilli: number | null;
  awakeMilli: number | null;
  lightMilli: number | null;
  slowWaveMilli: number | null;
  remMilli: number | null;
  noDataMilli: number | null;
  disturbanceCount: number | null;
  sleepCycleCount: number | null;
  sleepNeeded: unknown;
  recoveryState: string | null;
  recoveryScore: number | null;
  restingHr: number | null;
  hrvRmssd: number | null;
  spo2: number | null;
  skinTempC: number | null;
  userCalibrating: boolean | null;
  naps: unknown;
  workouts: unknown;
};

function roundTo(value: number | null, digits: number): number | null {
  if (value == null || !Number.isFinite(value)) {
    return null;
  }
  const factor = 10 ** digits;
  return Math.round(value * factor) / factor;
}

function finiteNumber(value: unknown): number | null {
  if (typeof value === "number" && Number.isFinite(value)) {
    return value;
  }
  if (typeof value === "string" && value.trim() !== "") {
    const parsed = Number(value);
    return Number.isFinite(parsed) ? parsed : null;
  }
  return null;
}

function textOrNull(value: unknown): string | null {
  return typeof value === "string" && value.length > 0 ? value : null;
}

export function whoopCaloriesKcal(kilojoule: number | null): number | null {
  if (kilojoule == null || !Number.isFinite(kilojoule)) {
    return null;
  }
  return Math.round(kilojoule / KJ_PER_KCAL);
}

export function whoopMinutes(milli: number | null): number | null {
  if (milli == null || !Number.isFinite(milli)) {
    return null;
  }
  return Math.round(milli / 60_000);
}

/** Time asleep is in-bed time minus awake time. */
export function whoopTimeAsleepMinutes(
  inBedMilli: number | null,
  awakeMilli: number | null
): number | null {
  if (
    inBedMilli == null ||
    awakeMilli == null ||
    !Number.isFinite(inBedMilli) ||
    !Number.isFinite(awakeMilli)
  ) {
    return null;
  }
  return Math.max(0, Math.round((inBedMilli - awakeMilli) / 60_000));
}

export function presentSleepNeeded(value: unknown): WhoopSleepNeeded | null {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    return null;
  }
  const row = value as Record<string, unknown>;
  const needed: WhoopSleepNeeded = {
    baselineMin: null,
    sleepDebtMin: null,
    recentStrainMin: null,
    recentNapMin: null,
  };
  for (const [key, field] of Object.entries(SLEEP_NEEDED_MINUTES)) {
    needed[field] = whoopMinutes(finiteNumber(row[key]));
  }
  return needed;
}

function presentNaps(value: unknown): WhoopNapView[] {
  if (!Array.isArray(value)) {
    return [];
  }
  return value.flatMap((item) => {
    if (typeof item !== "object" || item === null) {
      return [];
    }
    const nap = item as Record<string, unknown>;
    const start = textOrNull(nap.start);
    if (!start) {
      return [];
    }
    return [
      {
        start,
        end: textOrNull(nap.end),
        performance: roundTo(finiteNumber(nap.performance), 1),
        state: textOrNull(nap.scoreState),
      },
    ];
  });
}

function presentWorkouts(value: unknown): WhoopWorkoutView[] {
  if (!Array.isArray(value)) {
    return [];
  }
  return value.flatMap((item) => {
    if (typeof item !== "object" || item === null) {
      return [];
    }
    const workout = item as Record<string, unknown>;
    const start = textOrNull(workout.start);
    if (!start) {
      return [];
    }
    const energyKj = roundTo(finiteNumber(workout.kilojoule), 3);
    return [
      {
        sport: textOrNull(workout.sportName) ?? "workout",
        start,
        end: textOrNull(workout.end),
        strain: roundTo(finiteNumber(workout.strain), 2),
        avgHr: roundTo(finiteNumber(workout.averageHeartRate), 0),
        maxHr: roundTo(finiteNumber(workout.maxHeartRate), 0),
        energyKj,
        caloriesBurnedKcal: whoopCaloriesKcal(energyKj),
        distanceM: roundTo(finiteNumber(workout.distanceMeter), 1),
        state: textOrNull(workout.scoreState),
      },
    ];
  });
}

export function presentWhoopDay(cycle: WhoopCycleNumbers): WhoopDaySummary {
  const naps = presentNaps(cycle.naps);
  const workouts = presentWorkouts(cycle.workouts);
  const energyKj = roundTo(cycle.kilojoule, 3);
  return {
    date: cycle.localDate,
    recoveryScore: cycle.recoveryScore,
    recoveryState: cycle.recoveryState,
    hrvMs: roundTo(cycle.hrvRmssd, 1),
    restingHr: cycle.restingHr,
    strain: roundTo(cycle.strain, 2),
    energyKj,
    caloriesBurnedKcal: whoopCaloriesKcal(energyKj),
    avgHr: cycle.avgHr,
    maxHr: cycle.maxHr,
    steps: cycle.stepCount,
    sleepStart: cycle.sleepStart,
    sleepEnd: cycle.sleepEnd,
    timeAsleepMin: whoopTimeAsleepMinutes(cycle.inBedMilli, cycle.awakeMilli),
    timeInBedMin: whoopMinutes(cycle.inBedMilli),
    sleepPerformance: roundTo(cycle.performance, 1),
    sleepEfficiency: roundTo(cycle.efficiency, 1),
    sleepConsistency: roundTo(cycle.consistency, 1),
    napCount: naps.length,
    workoutCount: workouts.length,
  };
}

export function presentWhoopDayDetail(
  cycle: WhoopCycleNumbers
): WhoopDayDetail {
  return {
    ...presentWhoopDay(cycle),
    cycleStart: cycle.startTime,
    cycleEnd: cycle.endTime,
    timezoneOffset: cycle.timezoneOffset,
    strainState: cycle.strainState,
    sleepState: cycle.sleepState,
    respiratoryRate: roundTo(cycle.respiratoryRate, 1),
    disturbanceCount: cycle.disturbanceCount,
    sleepCycleCount: cycle.sleepCycleCount,
    awakeMin: whoopMinutes(cycle.awakeMilli),
    lightMin: whoopMinutes(cycle.lightMilli),
    slowWaveMin: whoopMinutes(cycle.slowWaveMilli),
    remMin: whoopMinutes(cycle.remMilli),
    noDataMin: whoopMinutes(cycle.noDataMilli),
    sleepNeeded: presentSleepNeeded(cycle.sleepNeeded),
    spo2: roundTo(cycle.spo2, 1),
    skinTempC: roundTo(cycle.skinTempC, 2),
    calibrating: cycle.userCalibrating,
    naps: presentNaps(cycle.naps),
    workouts: presentWorkouts(cycle.workouts),
  };
}

export function averageWhoop(values: Array<number | null>): number | null {
  let count = 0;
  let sum = 0;
  for (const value of values) {
    if (value == null || !Number.isFinite(value)) {
      continue;
    }
    count += 1;
    sum += value;
  }
  if (count === 0) {
    return null;
  }
  return Math.round((sum / count) * 10) / 10;
}

export function emptyWhoopAverages(): WhoopAverages {
  return {
    recoveryScore: null,
    hrvMs: null,
    restingHr: null,
    strain: null,
    timeAsleepMin: null,
    steps: null,
    caloriesBurnedKcal: null,
  };
}

export function whoopAverages(days: WhoopDaySummary[]): WhoopAverages {
  if (days.length === 0) {
    return emptyWhoopAverages();
  }
  return {
    recoveryScore: averageWhoop(days.map((day) => day.recoveryScore)),
    hrvMs: averageWhoop(days.map((day) => day.hrvMs)),
    restingHr: averageWhoop(days.map((day) => day.restingHr)),
    strain: averageWhoop(days.map((day) => day.strain)),
    timeAsleepMin: averageWhoop(days.map((day) => day.timeAsleepMin)),
    steps: averageWhoop(days.map((day) => day.steps)),
    caloriesBurnedKcal: averageWhoop(days.map((day) => day.caloriesBurnedKcal)),
  };
}

export function whoopScoreLabel(
  score: number | null,
  state: string | null,
  digits: number
): string {
  if (score != null && Number.isFinite(score)) {
    if (digits === 0) {
      return String(Math.round(score));
    }
    return score.toFixed(digits);
  }
  if (state && state !== "SCORED") {
    return state.replaceAll("_", " ").toLowerCase();
  }
  return "unscored";
}
