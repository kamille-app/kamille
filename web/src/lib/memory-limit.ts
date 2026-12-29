import { readFileSync } from "node:fs";
import { getLogger } from "@/lib/logger";

const MiB = 1024 * 1024;

/** Above this share of the limit, the watch logs a warning. */
export const MEMORY_WARN_RATIO = 0.85;
/** How often the watch samples memory. */
const WATCH_INTERVAL_MS = 10_000;
/** While memory stays high, the warning repeats at most this often. */
const WARN_REPEAT_MS = 60_000;

/** cgroup v1 reports "no limit" as a huge number near 2^63. */
const CGROUP_V1_UNLIMITED = 2 ** 60;

type ReadFile = (path: string) => string;

const readText: ReadFile = (path) => readFileSync(path, "utf8");

/**
 * The container's memory limit in bytes: MEMORY_LIMIT_MB when set, else the
 * cgroup v2 or v1 limit. Null when there is none (a laptop, or "max").
 */
export function readMemoryLimitBytes(
  read: ReadFile = readText,
  env: Record<string, string | undefined> = process.env
): number | null {
  const fromEnv = Number.parseInt(env.MEMORY_LIMIT_MB ?? "", 10);
  if (Number.isFinite(fromEnv) && fromEnv > 0) {
    return fromEnv * MiB;
  }
  for (const path of [
    "/sys/fs/cgroup/memory.max",
    "/sys/fs/cgroup/memory/memory.limit_in_bytes",
  ]) {
    let text: string;
    try {
      text = read(path).trim();
    } catch {
      continue;
    }
    if (text === "max") {
      return null;
    }
    const value = Number(text);
    if (Number.isFinite(value) && value > 0 && value < CGROUP_V1_UNLIMITED) {
      return value;
    }
    return null;
  }
  return null;
}

let cachedLimit: number | null | undefined;

/** The memory limit, read once per process. */
export function memoryLimitBytes(): number | null {
  if (cachedLimit === undefined) {
    cachedLimit = readMemoryLimitBytes();
  }
  return cachedLimit;
}

/** Resident memory of this process, in bytes. */
export function rssBytes(): number {
  return process.memoryUsage().rss;
}

function collectGarbage(): void {
  const runtime = globalThis as {
    Bun?: { gc?: (force: boolean) => void };
    gc?: () => void;
  };
  if (runtime.Bun?.gc) {
    runtime.Bun.gc(true);
  } else {
    runtime.gc?.();
  }
}

/**
 * True when `bytes` more fit under the memory limit, or there is no limit.
 * Runs a full garbage collection before saying no.
 */
export function hasMemoryHeadroom(
  bytes: number,
  options: { limit?: number | null; rss?: () => number } = {}
): boolean {
  const limit =
    options.limit === undefined ? memoryLimitBytes() : options.limit;
  if (!limit) {
    return true;
  }
  const rss = options.rss ?? rssBytes;
  if (limit - rss() >= bytes) {
    return true;
  }
  collectGarbage();
  return limit - rss() >= bytes;
}

export type MemorySample = { rss: number; limit: number };

/**
 * Decide what to log for one sample: "high" on crossing MEMORY_WARN_RATIO
 * (then again every WARN_REPEAT_MS while it stays there), "recovered" when it
 * falls back below, otherwise nothing.
 */
export function createMemoryWatch() {
  let highSince: number | null = null;
  let lastWarned = 0;
  return (sample: MemorySample, now: number): "high" | "recovered" | null => {
    const high = sample.rss >= sample.limit * MEMORY_WARN_RATIO;
    if (high) {
      if (highSince === null || now - lastWarned >= WARN_REPEAT_MS) {
        highSince ??= now;
        lastWarned = now;
        return "high";
      }
      return null;
    }
    if (highSince !== null) {
      highSince = null;
      return "recovered";
    }
    return null;
  };
}

let watchTimer: ReturnType<typeof setInterval> | undefined;

/**
 * Log a warning while this process's memory is close to the container limit,
 * so a later out-of-memory kill has a trail in the logs. Does nothing without
 * a limit. Safe to call more than once.
 */
export function startMemoryWatch(): void {
  const limit = memoryLimitBytes();
  if (!limit || watchTimer) {
    return;
  }
  const decide = createMemoryWatch();
  watchTimer = setInterval(() => {
    try {
      const memory = process.memoryUsage();
      const verdict = decide({ rss: memory.rss, limit }, Date.now());
      if (!verdict) {
        return;
      }
      const fields = {
        rssMiB: Math.round(memory.rss / MiB),
        heapUsedMiB: Math.round(memory.heapUsed / MiB),
        externalMiB: Math.round(memory.external / MiB),
        limitMiB: Math.round(limit / MiB),
      };
      if (verdict === "high") {
        getLogger().warn(fields, "[memory] Close to the memory limit");
      } else {
        getLogger().info(fields, "[memory] Back below the memory warning");
      }
    } catch {
      // Watching memory must never break the server.
    }
  }, WATCH_INTERVAL_MS);
  watchTimer.unref?.();
}
