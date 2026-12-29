/**
 * JSON Logger
 *
 * Structured logging with PostHog integration.
 * Routes errors through serverException with sampling.
 */

import { getLogger } from "../logger";

type LogContext = {
  requestId?: string;
  userId?: string;
  route?: string;
  durationMs?: number;
  [key: string]: unknown;
};

// type LogLevel = "debug" | "info" | "warn" | "error";

/**
 * Format log entry as JSON
 */
// function formatLog(
//   level: LogLevel,
//   message: string,
//   context?: LogContext
// ): Record<string, unknown> {
//   return {
//     level,
//     time: new Date().toISOString(),
//     msg: message,
//     ...context,
//   };
// }

/**
 * Debug log
 */
export function debug(_message: string, _context?: LogContext): void {
  // if (process.env.POSTHOG_DEBUG === "true") {
  // }
}

/**
 * Info log
 */
export function info(_message: string, _context?: LogContext): void {}

/**
 * Warn log
 */
export function warn(_message: string, _context?: LogContext): void {}

/**
 * Error log
 */
export function error(error: Error | unknown, context?: LogContext): void {
  getLogger().error({ err: error, ...context });
}
