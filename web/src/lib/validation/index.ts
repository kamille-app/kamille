import { type } from "arktype";
import type { Type } from "arktype";
import { searchText } from "@/lib/http/search-text";

export { type };
export type { Type };

const jsonHeaders = { "Content-Type": "application/json" };

export type ValidationIssue = {
  path: PropertyKey[];
  message: string;
};

export class ValidationError extends Error {
  readonly issues: ValidationIssue[];

  constructor(summary: string, issues: ValidationIssue[]) {
    super(summary);
    this.name = "ValidationError";
    this.issues = issues;
  }

  /** Same list as `issues`, matching the field existing routes read from Zod. */
  get errors(): ValidationIssue[] {
    return this.issues;
  }

  flatten(): {
    formErrors: string[];
    fieldErrors: Record<string, string[]>;
  } {
    const formErrors: string[] = [];
    const fieldErrors: Record<string, string[]> = {};
    for (const issue of this.issues) {
      const head = issue.path[0];
      if (head === undefined) {
        formErrors.push(issue.message);
        continue;
      }
      const key = String(head);
      const bucket = fieldErrors[key] ?? [];
      bucket.push(issue.message);
      fieldErrors[key] = bucket;
    }
    return { formErrors, fieldErrors };
  }
}

export function isValidationError(error: unknown): error is ValidationError {
  return error instanceof ValidationError;
}

function toValidationError(
  errors: InstanceType<typeof type.errors>
): ValidationError {
  return new ValidationError(
    errors.summary,
    [...errors].map((issue) => ({
      path: [...issue.path],
      message: issue.message,
    }))
  );
}

export function parse<T extends Type>(schema: T, data: unknown): T["infer"] {
  const result = schema(data);
  if (result instanceof type.errors) {
    throw toValidationError(result);
  }
  return result;
}

export function safeParse<T extends Type>(
  schema: T,
  data: unknown
):
  | { success: true; data: T["infer"] }
  | { success: false; error: ValidationError } {
  const result = schema(data);
  if (result instanceof type.errors) {
    return { success: false, error: toValidationError(result) };
  }
  return { success: true, data: result };
}

/**
 * `parse`, where a field that was left out and can be `null` is `null`. Others
 * stay missing, and are said to be. `except` is for fields of the whole that
 * have to be there all the same. Changes `data`, which has to be plain JSON.
 */
export function parseWithNulls<T extends Type>(
  schema: T,
  data: unknown,
  except: readonly PropertyKey[] = []
): T["infer"] {
  const first = schema(data);
  if (!(first instanceof type.errors)) {
    return first;
  }
  const filled = new Map<string, { inside: any; key: PropertyKey }>();
  for (const { code, path } of first) {
    const key = path.at(-1);
    if (
      code === "required" &&
      key !== undefined &&
      !(path.length === 1 && except.includes(key))
    ) {
      const inside = path
        .slice(0, -1)
        .reduce((part: any, name) => part[name], data);
      inside[key] = null;
      filled.set(JSON.stringify(path), { inside, key });
    }
  }
  const second = schema(data);
  if (second instanceof type.errors) {
    for (const { path } of second) {
      const wrong = filled.get(JSON.stringify(path));
      if (wrong) {
        delete wrong.inside[wrong.key];
      }
    }
  }
  return parse(schema, data);
}

/** Object schema that drops keys the caller did not declare. */
export function body<const def>(
  definition: type.validate<def>
): type.instantiate<def> {
  return type
    .raw(definition)
    .onUndeclaredKey("delete") as type.instantiate<def>;
}

export function trimmedString(min: number, max: number) {
  const bounded =
    min > 0
      ? type("string").atLeastLength(min).atMostLength(max)
      : type("string").atMostLength(max);
  return type("string.trim").to(bounded);
}

export const positiveFinite = type("number > 0").narrow(
  (value, ctx) => Number.isFinite(value) || ctx.mustBe("finite")
);

export const uuid = type("string.uuid");

const ISO_DATETIME_Z =
  /^(?:(?:\d\d[2468][048]|\d\d[13579][26]|\d\d0[48]|[02468][048]00|[13579][26]00)-02-29|\d{4}-(?:(?:0[13578]|1[02])-(?:0[1-9]|[12]\d|3[01])|(?:0[469]|11)-(?:0[1-9]|[12]\d|30)|02-(?:0[1-9]|1\d|2[0-8])))T(?:[01]\d|2[0-3]):[0-5]\d:[0-5]\d(?:\.\d+)?Z$/;

/** Zod's default `datetime()`: calendar date, seconds, and a `Z` offset. */
export const isoDateTime = type("string").narrow(
  (value, ctx) =>
    ISO_DATETIME_Z.test(value) ||
    ctx.reject({ message: "Invalid ISO datetime" })
);

export const optionalHttpWebsite = type("string.trim | null | undefined")
  .pipe((value) => (value == null || value === "" ? null : value))
  .to(
    type("string.url | null").narrow((value, ctx) => {
      if (value === null) {
        return true;
      }
      return (
        value.startsWith("http://") ||
        value.startsWith("https://") ||
        ctx.reject({
          message: "Website must start with http:// or https://",
        })
      );
    })
  );

export const activitySport = type(
  "'run' | 'ride' | 'walk' | 'hike' | 'strength' | 'other'"
);

export const measurementInput = type({
  name: trimmedString(1, 40),
  kind: "'weight' | 'length' | 'custom'",
  value: positiveFinite,
  unit: trimmedString(1, 16),
}).narrow((measurement, ctx) => {
  if (
    measurement.kind === "weight" &&
    measurement.unit !== "kg" &&
    measurement.unit !== "lbs"
  ) {
    return ctx.reject({
      message: "Weight measurements must use kg or lbs",
      path: ["unit"],
    });
  }
  if (
    measurement.kind === "length" &&
    measurement.unit !== "cm" &&
    measurement.unit !== "in"
  ) {
    return ctx.reject({
      message: "Length measurements must use cm or in",
      path: ["unit"],
    });
  }
  return true;
});

const usernameValue = type(/^[a-z0-9_-]{3,30}$/);
// Postgres cannot take a zero byte in text, so nothing stored has one.
const noZeroByte = (value: string) => !value.includes("\0");
const textId = type("1 <= string <= 128").narrow(noZeroByte);

export function assertUuid(value: string, message: string): void {
  if (uuid(value) instanceof type.errors) {
    throw new Response(JSON.stringify({ error: message }), {
      status: 404,
      headers: jsonHeaders,
    });
  }
}

export function isUsername(value: string): boolean {
  return !(usernameValue(value) instanceof type.errors);
}

export function assertUsername(value: string): void {
  if (!isUsername(value)) {
    throw new Response(JSON.stringify({ error: "User not found" }), {
      status: 404,
      headers: jsonHeaders,
    });
  }
}

export function assertTextId(value: string, message: string): void {
  if (textId(value) instanceof type.errors) {
    throw new Response(JSON.stringify({ error: message }), {
      status: 404,
      headers: jsonHeaders,
    });
  }
}

const exerciseName = type("1 <= string <= 160").narrow(noZeroByte);

export function assertExerciseName(value: string): void {
  if (exerciseName(value) instanceof type.errors) {
    throw new Response(JSON.stringify({ error: "Exercise not found" }), {
      status: 404,
      headers: jsonHeaders,
    });
  }
}

function queryCount(fallback: number, max: number) {
  return type("string | null").pipe((value): number => {
    if (value == null || value === "") {
      return fallback;
    }
    const parsed = Number.parseInt(value, 10);
    if (Number.isNaN(parsed) || parsed < 1) {
      return fallback;
    }
    return Math.min(parsed, max);
  });
}

const limit20 = queryCount(20, 100);
const limit10 = queryCount(10, 50);
const pageNumber = queryCount(1, 1_000_000);
const pageSize20 = type({ limit: limit20, page: pageNumber });
const pageSize10 = type({ limit: limit10, page: pageNumber });

export function parsePage(url: URL, size: "10" | "20" = "20") {
  const parsed = parse(size === "10" ? pageSize10 : pageSize20, {
    limit: url.searchParams.get("limit"),
    page: url.searchParams.get("page"),
  });
  return {
    page: parsed.page,
    limit: parsed.limit,
    offset: (parsed.page - 1) * parsed.limit,
  };
}

export function parseLimit(url: URL, size: "10" | "20" = "20"): number {
  return parse(
    size === "10" ? limit10 : limit20,
    url.searchParams.get("limit")
  );
}

export function queryDate(message: string) {
  return type("string")
    .narrow((value, ctx) => {
      if (Number.isNaN(new Date(value).getTime())) {
        return ctx.reject({ message });
      }
      return true;
    })
    .pipe((value) => new Date(value));
}

export const lenientQueryLimit = type("string").pipe((value): number => {
  const parsed = Number.parseInt(value, 10);
  if (Number.isNaN(parsed) || parsed < 1) {
    return 10;
  }
  return Math.min(parsed, 50);
});

function optionalDate(
  value: string | null,
  endOfDay: boolean
): Date | undefined {
  if (value == null || value === "") {
    return undefined;
  }
  const parsed = new Date(value);
  if (Number.isNaN(parsed.getTime())) {
    return undefined;
  }
  if (endOfDay && !value.includes("T")) {
    parsed.setUTCHours(23, 59, 59, 999);
  }
  return parsed;
}

const summaryQuery = type({
  limit: limit20,
  page: pageNumber,
  from: type("string | null").pipe((value) => optionalDate(value, false)),
  to: type("string | null").pipe((value) => optionalDate(value, true)),
  q: type("string | null").pipe((value, ctx) => {
    const trimmed = value?.trim() ?? "";
    if (!trimmed) {
      return undefined;
    }
    if (trimmed.length > 200) {
      return ctx.error({
        message: "Search query must be at most 200 characters",
      });
    }
    return trimmed;
  }),
  source: type("string | null").pipe((value): "hevy" | "strava" | "all" =>
    value === "hevy" || value === "strava" ? value : "all"
  ),
  sport: type("string | null").pipe((value, ctx) => {
    if (value == null || value === "") {
      return undefined;
    }
    const parsed = activitySport(value);
    if (parsed instanceof type.errors) {
      return ctx.error({ message: "Invalid sport" });
    }
    return parsed;
  }),
});

export function parseFitnessSummaryQuery(url: URL) {
  const parsed = parse(summaryQuery, {
    limit: url.searchParams.get("limit"),
    page: url.searchParams.get("page"),
    from: url.searchParams.get("from"),
    to: url.searchParams.get("to"),
    q: searchText(url),
    source: url.searchParams.get("source"),
    sport: url.searchParams.get("sport"),
  });
  return {
    ...parsed,
    offset: (parsed.page - 1) * parsed.limit,
  };
}

const exerciseQuery = type("string | null").pipe((value, ctx) => {
  const trimmed = value?.trim() ?? "";
  if (!trimmed) {
    return undefined;
  }
  if (trimmed.length > 120) {
    return ctx.error({
      message: "Exercise search must be at most 120 characters",
    });
  }
  return trimmed;
});

export function parseExerciseQuery(value: string | null): string | undefined {
  return parse(exerciseQuery, value);
}

const oauthCode = type("1 <= string <= 2048");

export function parseOAuthCode(value: string | null): string | undefined {
  if (value == null) {
    return undefined;
  }
  return parse(oauthCode, value);
}

export const stravaWebhookChallenge = type({
  mode: "'subscribe'",
  token: "string >= 1",
  challenge: "string >= 1",
});

export const stravaWebhookEvent = type({
  object_type: "'activity' | 'athlete'",
  aspect_type: "'create' | 'update' | 'delete'",
  object_id: "number.integer",
  owner_id: "number.integer",
  subscription_id: "number.integer",
  event_time: "number.integer",
  "updates?": { "[string]": "unknown" },
});
