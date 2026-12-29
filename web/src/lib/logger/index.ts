/**
 * JSON logger
 *
 * Provides structured JSON logging with redaction, correlation IDs,
 *
 * NOTE: Using console-based logger instead of pino to avoid nf3 file tracing
 * issues with node:buffer during Nitro production builds.
 */

import { serviceVersion } from "@/lib/telemetry/version";
import { DEFAULT_REDACT_PATHS } from "./redact-defaults";
import {
  isError,
  redactErrorForLog,
  redactStatementText,
} from "./redact-error";

export type LogContext = {
  trace_id: string;
  span_id: string;
};

type LogContextProvider = () => LogContext | undefined;

let logContextProvider: LogContextProvider | undefined;

/**
 * Telemetry registers this when tracing starts. With nothing registered the
 * logger adds no trace fields and does not load the OpenTelemetry API.
 */
export function setLogContextProvider(
  provider: LogContextProvider | undefined
): void {
  logContextProvider = provider;
}

// Define a minimal Logger interface that matches pino's API
export type Logger = {
  trace(obj: object, msg?: string): void;
  trace(msg: string): void;
  debug(obj: object, msg?: string): void;
  debug(msg: string): void;
  info(obj: object, msg?: string): void;
  info(msg: string): void;
  warn(obj: object, msg?: string): void;
  warn(msg: string): void;
  error(obj: object, msg?: string): void;
  error(msg: string): void;
  fatal(obj: object, msg?: string): void;
  fatal(msg: string): void;
  silent(): void;
  child(bindings: Record<string, unknown>): Logger;
};

// Environment variables
const SERVICE_NAME = process.env.SERVICE_NAME || "kamille";
const APP_VERSION = serviceVersion();

// Function to get redaction paths dynamically (reads from env each time)
function getRedactPaths(): string[] {
  const paths: string[] = [...DEFAULT_REDACT_PATHS];
  const envRedact = process.env.LOG_REDACT || "";
  if (envRedact) {
    const envPaths = envRedact
      .split(",")
      .map((p) => p.trim())
      .filter(Boolean);
    paths.push(...envPaths);
  }
  return paths;
}

// Console-based logger that matches pino's interface
const logLevels = {
  trace: 10,
  debug: 20,
  info: 30,
  warn: 40,
  error: 50,
  fatal: 60,
  silent: 100,
};

// Function to get current log level (reads from env each time)
function getCurrentLogLevel(): number {
  const level = process.env.LOG_LEVEL || "info";
  return logLevels[level as keyof typeof logLevels] || logLevels.info;
}

function shouldLog(level: keyof typeof logLevels): boolean {
  return logLevels[level] >= getCurrentLogLevel();
}

/**
 * Redact sensitive values from an object based on path patterns
 * Supports patterns like:
 * - "password" - direct property
 * - "req.headers.authorization" - nested property
 * - "*.password" - wildcard for any object with password property
 *
 * Top-level and wildcard names match keys case-insensitively and ignore
 * "-" and "_", so "*.apiKey" also redacts "api_key" and "API-KEY".
 */

function normalizeKey(key: string): string {
  return key.toLowerCase().replace(/[-_]/g, "");
}

function redactObject(
  obj: Record<string, unknown>,
  paths: string[]
): Record<string, unknown> {
  const redacted = { ...obj };
  const REDACTED_VALUE = "[Redacted]";

  // Create a set of simple field names to redact (no dots, no wildcards)
  const simpleFields = new Set<string>();
  const nestedPaths: string[] = [];
  const wildcardFields = new Set<string>();

  for (const path of paths) {
    if (path.includes("*")) {
      // Wildcard pattern like "*.password"
      const field = path.replace("*.", "");
      if (field) {
        wildcardFields.add(normalizeKey(field));
      }
    } else if (path.includes(".")) {
      // Nested path like "req.headers.authorization"
      nestedPaths.push(path);
    } else {
      // Simple field name like "password"
      simpleFields.add(normalizeKey(path));
    }
  }

  // Redact simple top-level fields
  for (const key of Object.keys(redacted)) {
    if (simpleFields.has(normalizeKey(key))) {
      redacted[key] = REDACTED_VALUE;
    }
  }

  // Redact nested paths
  for (const path of nestedPaths) {
    const parts = path.split(".");
    let current: unknown = redacted;

    // Navigate to the parent object
    for (let i = 0; i < parts.length - 1; i++) {
      if (
        typeof current === "object" &&
        current !== null &&
        parts[i] in current
      ) {
        current = (current as Record<string, unknown>)[parts[i]];
      } else {
        current = null;
        break;
      }
    }

    // Redact the final property
    if (typeof current === "object" && current !== null && parts.at(-1)) {
      const finalKey = parts.at(-1);
      if (finalKey) {
        (current as Record<string, unknown>)[finalKey] = REDACTED_VALUE;
      }
    }
  }

  // Redact wildcard fields recursively
  function redactWildcard(value: unknown): unknown {
    if (typeof value !== "object" || value === null) {
      return value;
    }

    if (Array.isArray(value)) {
      return value.map(redactWildcard);
    }

    const result: Record<string, unknown> = {};
    for (const [key, val] of Object.entries(value)) {
      if (wildcardFields.has(normalizeKey(key))) {
        result[key] = REDACTED_VALUE;
      } else if (typeof val === "object" && val !== null) {
        result[key] = redactWildcard(val);
      } else {
        result[key] = val;
      }
    }
    return result;
  }

  // Apply wildcard redaction
  return redactWildcard(redacted) as Record<string, unknown>;
}

/**
 * Plain data for JSON. Every error in it, at any depth and with its causes,
 * loses the values of the statement that failed: see `./redact-error`.
 */
export function serializeLogValue(
  value: unknown,
  seen?: WeakSet<object>
): unknown {
  if (isError(value)) {
    return redactErrorForLog(value);
  }
  if (typeof value === "string") {
    return redactStatementText(value);
  }
  if (typeof value !== "object" || value === null || value instanceof Date) {
    return typeof value === "bigint" ? value.toString() : value;
  }
  const visited = seen ?? new WeakSet<object>();
  if (visited.has(value)) {
    return "[Circular]";
  }
  visited.add(value);
  if (Array.isArray(value)) {
    return value.map((item) => serializeLogValue(item, visited));
  }
  const result: Record<string, unknown> = {};
  for (const [key, entry] of Object.entries(value)) {
    // Anything can be thrown: of an object that is no Error, only the fields
    // an error has are logged.
    result[key] =
      key === "err" && typeof entry === "object" && entry !== null
        ? redactErrorForLog(entry)
        : serializeLogValue(entry, visited);
  }
  return result;
}

function formatLog(
  level: string,
  objOrMsg: unknown,
  ...args: unknown[]
): string {
  const timestamp = new Date().toISOString();
  let msg = "";
  let data: Record<string, unknown> = {};

  if (typeof objOrMsg === "string") {
    msg = objOrMsg;
    if (args.length > 0 && typeof args[0] === "object") {
      data = args[0] as Record<string, unknown>;
    }
  } else if (typeof objOrMsg === "object" && objOrMsg !== null) {
    // An error on its own, as in `log.error(error)`, has no fields to spread.
    data = isError(objOrMsg)
      ? { err: objOrMsg }
      : (objOrMsg as Record<string, unknown>);
    if (args.length > 0 && typeof args[0] === "string") {
      msg = args[0];
    }
  }

  const redactedData = redactObject(
    serializeLogValue(data) as Record<string, unknown>,
    getRedactPaths()
  );

  const logEntry: Record<string, unknown> = {
    level,
    time: timestamp,
    service: SERVICE_NAME,
    version: APP_VERSION,
    env: process.env.NODE_ENV || "development",
    msg: redactStatementText(msg),
    ...redactedData,
  };
  const logContext = logContextProvider?.();
  if (logContext?.trace_id && logContext.span_id) {
    logEntry.trace_id = logContext.trace_id;
    logEntry.span_id = logContext.span_id;
  }

  try {
    return JSON.stringify(logEntry);
  } catch (err) {
    // Fallback for serialization errors (circular refs, BigInt, etc.)
    return JSON.stringify({
      level,
      time: timestamp,
      service: SERVICE_NAME,
      version: APP_VERSION,
      env: process.env.NODE_ENV || "development",
      msg: redactStatementText(msg) || "[Serialization Error]",
      serializationError: redactErrorForLog(err).message,
      nonSerializableData: true,
      ...(logEntry.trace_id
        ? { trace_id: logEntry.trace_id, span_id: logEntry.span_id }
        : {}),
    });
  }
}

function handleError(objOrMsg: unknown, ...args: unknown[]): void {
  if (!shouldLog("error")) {
    return;
  }

  const logOutput = formatLog("error", objOrMsg, ...args);
  console.error(logOutput);

  // Extract error from arguments
  // Supports: Error instance, { err: Error }, or { error: Error }
  const context: { route?: string; requestId?: string; distinctId?: string } =
    {};

  // Try to extract error from first argument
  const obj = objOrMsg as Record<string, unknown>;
  // Extract context
  if (obj.route) {
    context.route = String(obj.route);
  }
  if (obj.requestId) {
    context.requestId = String(obj.requestId);
  }
  if (obj.distinctId) {
    context.distinctId = String(obj.distinctId);
  }
}

const logger: Logger = {
  trace: (objOrMsg: unknown, ...args: unknown[]) => {
    if (shouldLog("trace")) {
      const logOutput = formatLog("trace", objOrMsg, ...args);
      console.log(logOutput);
    }
  },
  debug: (objOrMsg: unknown, ...args: unknown[]) => {
    if (shouldLog("debug")) {
      const logOutput = formatLog("debug", objOrMsg, ...args);
      console.log(logOutput);
    }
  },
  info: (objOrMsg: unknown, ...args: unknown[]) => {
    if (shouldLog("info")) {
      const logOutput = formatLog("info", objOrMsg, ...args);
      console.log(logOutput);
    }
  },
  warn: (objOrMsg: unknown, ...args: unknown[]) => {
    if (shouldLog("warn")) {
      const logOutput = formatLog("warn", objOrMsg, ...args);
      console.warn(logOutput);
    }
  },
  error: handleError,
  fatal: (objOrMsg: unknown, ...args: unknown[]) => {
    if (shouldLog("fatal")) {
      const logOutput = formatLog("fatal", objOrMsg, ...args);
      console.error(logOutput);
    }
  },
  silent: () => {
    // No-op for silent level
  },
  child: (bindings: Record<string, unknown>) => {
    // Factory function to create a child logger with accumulated bindings
    const createChildLogger = (
      accumulatedBindings: Record<string, unknown>
    ): Logger => {
      // Helper to create child method with binding injection
      const createChildMethod = (
        parentMethod: (objOrMsg: unknown, ...args: unknown[]) => void
      ) => {
        return (objOrMsg: unknown, ...args: unknown[]) => {
          if (typeof objOrMsg === "string") {
            // Called as: child.info("message") -> merge bindings and call parent
            parentMethod({ ...accumulatedBindings }, objOrMsg);
          } else {
            // Called as: child.info(obj) or child.info(obj, "msg")
            const mergedObj = {
              ...accumulatedBindings,
              ...(objOrMsg || {}),
            };
            parentMethod(mergedObj, ...(args as [string?]));
          }
        };
      };

      return {
        trace: createChildMethod(
          logger.trace as (objOrMsg: unknown, ...args: unknown[]) => void
        ),
        debug: createChildMethod(
          logger.debug as (objOrMsg: unknown, ...args: unknown[]) => void
        ),
        info: createChildMethod(
          logger.info as (objOrMsg: unknown, ...args: unknown[]) => void
        ),
        warn: createChildMethod(
          logger.warn as (objOrMsg: unknown, ...args: unknown[]) => void
        ),
        error: createChildMethod(
          logger.error as (objOrMsg: unknown, ...args: unknown[]) => void
        ),
        fatal: createChildMethod(
          logger.fatal as (objOrMsg: unknown, ...args: unknown[]) => void
        ),
        silent: logger.silent as () => void,
        child: (newBindings: Record<string, unknown>) => {
          // Accumulate bindings: merge current bindings with new bindings
          const mergedBindings = { ...accumulatedBindings, ...newBindings };
          // Recursively create a new child logger with accumulated bindings
          return createChildLogger(mergedBindings);
        },
      };
    };

    return createChildLogger(bindings);
  },
};

/**
 * Get the singleton logger instance
 */
export function getLogger(): Logger {
  return logger;
}

/**
 * Create a child logger with bindings
 *
 * @param bindings - Key-value pairs to include in all log entries
 * @returns Child logger instance
 */
export function child(bindings: Record<string, unknown>): Logger {
  return logger.child(bindings);
}

/**
 * Create a per-request logger with correlation ID
 *
 * @param bindings - Request context (requestId, userId, routeId, etc.)
 * @returns Child logger instance
 */
export function withRequest(bindings: {
  requestId: string;
  userId?: string;
  routeId?: string;
  [key: string]: unknown;
}): Logger {
  return child(bindings);
}

// Export convenience methods that proxy to logger
export const log = {
  trace: logger.trace.bind(logger),
  debug: logger.debug.bind(logger),
  info: logger.info.bind(logger),
  warn: logger.warn.bind(logger),
  error: logger.error.bind(logger),
  fatal: logger.fatal.bind(logger),
  silent: logger.silent.bind(logger),
};

// Export default logger instance
export default logger;
