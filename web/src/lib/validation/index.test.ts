import { describe, expect, it } from "vitest";
import {
  activitySport,
  assertUuid,
  body,
  isoDateTime,
  lenientQueryLimit,
  measurementInput,
  optionalHttpWebsite,
  parse,
  parseExerciseQuery,
  parseFitnessSummaryQuery,
  parseOAuthCode,
  parsePage,
  parseWithNulls,
  positiveFinite,
  queryDate,
  safeParse,
  stravaWebhookEvent,
  trimmedString,
  uuid,
  ValidationError,
} from "./index";

describe("arktype validation", () => {
  it("parses a closed body and reports field errors", () => {
    const schema = body({
      name: trimmedString(1, 4),
      "note?": "string",
    });
    expect(parse(schema, { name: "  ab  ", extra: 1 })).toEqual({ name: "ab" });

    const invalid = safeParse(schema, { note: "x" });
    expect(invalid.success).toBe(false);
    if (!invalid.success) {
      expect(invalid.error).toBeInstanceOf(ValidationError);
      expect(invalid.error.flatten().fieldErrors.name?.length).toBeGreaterThan(
        0
      );
      expect(invalid.error.errors).toEqual(invalid.error.issues);
    }
  });

  it("rejects non-finite positives and keeps calendar datetimes strict", () => {
    expect(parse(positiveFinite, 1.5)).toBe(1.5);
    expect(safeParse(positiveFinite, Infinity).success).toBe(false);
    expect(parse(isoDateTime, "2024-01-02T03:04:05.1Z")).toBe(
      "2024-01-02T03:04:05.1Z"
    );
    expect(safeParse(isoDateTime, "2024-01-02T03:04:05+00:00").success).toBe(
      false
    );
    expect(safeParse(isoDateTime, "2024-02-31T00:00:00Z").success).toBe(false);
  });

  it("normalizes websites and measurement units", () => {
    expect(parse(optionalHttpWebsite, "  https://example.com ")).toBe(
      "https://example.com"
    );
    expect(parse(optionalHttpWebsite, "   ")).toBeNull();
    expect(safeParse(optionalHttpWebsite, "ftp://example.com").success).toBe(
      false
    );
    expect(
      parse(measurementInput, {
        name: " Weight ",
        kind: "weight",
        value: 80,
        unit: " kg ",
      })
    ).toEqual({ name: "Weight", kind: "weight", value: 80, unit: "kg" });
    const bad = safeParse(measurementInput, {
      name: "Waist",
      kind: "length",
      value: 30,
      unit: "kg",
    });
    expect(bad.success).toBe(false);
    if (!bad.success) {
      expect(bad.error.flatten().fieldErrors.unit?.[0]).toContain("cm or in");
    }
  });

  it("bounds pages and cursors", () => {
    const url = new URL("https://kamille.test/feed?limit=500&page=0");
    expect(parsePage(url)).toEqual({ page: 1, limit: 100, offset: 0 });
    expect(
      parsePage(new URL("https://kamille.test/p?limit=nope"), "10")
    ).toEqual({ page: 1, limit: 10, offset: 0 });
    expect(parse(lenientQueryLimit, "80")).toBe(50);
    expect(parse(lenientQueryLimit, "nope")).toBe(10);
  });

  it("validates summary filters and ids", () => {
    const url = new URL(
      "https://kamille.test/api/fitness/summary?from=2024-01-02&to=2024-01-03&source=strava&q=%20run%20&sport=ride"
    );
    const summary = parseFitnessSummaryQuery(url);
    expect(summary.source).toBe("strava");
    expect(summary.sport).toBe("ride");
    expect(summary.q).toBe("run");
    expect(summary.from?.toISOString()).toBe("2024-01-02T00:00:00.000Z");
    expect(summary.to?.toISOString()).toBe("2024-01-03T23:59:59.999Z");
    expect(
      parseFitnessSummaryQuery(new URL("https://kamille.test/?source=nope"))
        .source
    ).toBe("all");
    expect(() =>
      parseFitnessSummaryQuery(new URL("https://kamille.test/?sport=swim"))
    ).toThrow(ValidationError);
    expect(parseExerciseQuery("  squat  ")).toBe("squat");
    expect(() => parseExerciseQuery("x".repeat(121))).toThrow(ValidationError);
    expect(parse(activitySport, "strength")).toBe("strength");
    expect(
      parse(queryDate("Invalid from date"), "2024-05-01").toISOString()
    ).toBe("2024-05-01T00:00:00.000Z");
    expect(safeParse(queryDate("Invalid from date"), "nope").success).toBe(
      false
    );

    expect(() => assertUuid("not-a-uuid", "Workout not found")).toThrow(
      Response
    );
    expect(
      safeParse(uuid, "550e8400-e29b-41d4-a716-446655440000").success
    ).toBe(true);
    expect(parseOAuthCode("abc")).toBe("abc");
    expect(() => parseOAuthCode("x".repeat(2049))).toThrow(ValidationError);
    expect(
      parse(stravaWebhookEvent, {
        object_type: "activity",
        aspect_type: "create",
        object_id: 1,
        owner_id: 2,
        subscription_id: 3,
        event_time: 4,
      }).object_type
    ).toBe("activity");
  });
});

describe("parseWithNulls", () => {
  const schema = body({
    id: "string",
    note: "string | null",
    "extra?": "number | null",
    sets: body({ reps: "number | null", kind: "string" }).array(),
  });
  const problems = (data: unknown, except: string[] = []) => {
    try {
      return parseWithNulls(schema, data, except);
    } catch (error) {
      return (error as ValidationError).issues.map(
        ({ path, message }) => `${path.join(".")}: ${message}`
      );
    }
  };

  it("takes a field that was left out for null, at any depth", () => {
    expect(problems({ id: "a", sets: [{ kind: "x" }, { kind: "y" }] })).toEqual(
      {
        id: "a",
        note: null,
        sets: [
          { reps: null, kind: "x" },
          { reps: null, kind: "y" },
        ],
      }
    );
  });

  it("says only of the others that they are missing", () => {
    expect(problems({ sets: [{}] })).toEqual([
      "id: must be a string (was missing)",
      "sets.0.kind: must be a string (was missing)",
    ]);
    expect(problems({ id: 1, sets: [] })).toEqual(["id: must be a string"]);
    expect(problems({ id: "a", sets: [] }, ["note"])).toEqual([
      "note: must be a string or null (was missing)",
    ]);
    expect(problems(null)).toHaveLength(1);
  });
});
