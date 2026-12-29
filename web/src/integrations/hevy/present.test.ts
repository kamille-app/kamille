import { describe, expect, it } from "vitest";
import {
  presentHevyExport,
  type HevyExportFacts,
} from "@/integrations/hevy/present";

const base: HevyExportFacts = {
  status: "pending",
  revision: 1,
  sentRevision: null,
  hevyWorkoutId: null,
  permanent: false,
  lastError: null,
  attempts: 0,
  hevyMissingAt: null,
};

const on = { deliveryOn: true };
const off = { deliveryOn: false };

function line(view: ReturnType<typeof presentHevyExport>) {
  return view ? `${view.headline}${view.reason ? `. ${view.reason}` : ""}` : "";
}

describe("Hevy line on the workout page", () => {
  it("says Sending, then Also in Hevy", () => {
    expect(presentHevyExport(base, on)).toMatchObject({
      state: "sending",
      retry: false,
    });
    expect(
      presentHevyExport(
        { ...base, status: "sent", sentRevision: 1, hevyWorkoutId: "h" },
        on
      )
    ).toMatchObject({
      state: "sent",
      headline: "Also in Hevy",
      hevyCopy: true,
    });
  });

  it("does not say Sending while delivery is off (point 10)", () => {
    const edited = {
      ...base,
      status: "pending" as const,
      revision: 2,
      sentRevision: 1,
      hevyWorkoutId: "h",
    };
    expect(presentHevyExport(edited, off)).toMatchObject({
      state: "sent",
      headline: "Also in Hevy",
    });
    expect(presentHevyExport(base, off)).toBeNull();
  });

  it("says the copy was not updated when only the update failed (point 11)", () => {
    expect(
      presentHevyExport(
        {
          ...base,
          status: "failed",
          permanent: true,
          revision: 2,
          sentRevision: 1,
          hevyWorkoutId: "h",
          lastError: "Hevy refused this workout.",
        },
        on
      )
    ).toMatchObject({
      state: "not_updated",
      headline: "Hevy copy not updated",
      retry: true,
    });
  });

  it("says once that the copy was deleted in Hevy, with no Try again (point 11)", () => {
    const view = presentHevyExport(
      {
        ...base,
        status: "failed",
        permanent: true,
        hevyWorkoutId: "h",
        hevyMissingAt: new Date(),
      },
      on
    );
    expect(view).toMatchObject({
      state: "removed",
      retry: false,
      hevyCopy: false,
    });
    expect(line(view)).toBe("Deleted in Hevy. Kamille no longer updates it.");
  });

  it("says Kamille keeps trying after the first few tries (point 12)", () => {
    expect(line(presentHevyExport({ ...base, attempts: 2 }, on))).toBe(
      "Sending to Hevy"
    );
    const view = presentHevyExport({ ...base, attempts: 3 }, on);
    expect(view).toMatchObject({ state: "retrying", retry: true });
    expect(line(view)).toBe("Not sent to Hevy yet. Kamille keeps trying.");
  });

  it("never says not sent twice in one line (point 13)", () => {
    const reasons = [
      "Hevy's custom exercise limit is reached.",
      "Hevy has no matching exercise for this activity.",
      "Hevy refused this workout.",
    ];
    for (const reason of reasons) {
      const text = line(
        presentHevyExport(
          { ...base, status: "failed", permanent: true, lastError: reason },
          on
        )
      );
      expect(text.match(/not sent/gi)).toHaveLength(1);
    }
  });
});
