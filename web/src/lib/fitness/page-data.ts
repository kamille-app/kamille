import { readBrowserTimeZone } from "@/lib/training-week/assemble";
import type { PageRequest } from "./page-data-response";
import type { LoadResult } from "@/lib/http/load-result";
import { isChunkLoadError } from "@/lib/stale-chunks";

// Preserve error statuses even for non-JSON responses. The live page also
// needs the exact JSON body of a 404 before offering to start a workout.
async function fetchPageData(
  url: string,
  request: PageRequest | { page: "live" }
): Promise<LoadResult> {
  try {
    const response = await fetch(url, {
      mode: "same-origin",
      credentials: "same-origin",
      cache: "no-store",
      redirect: "error",
    });
    const { status } = response;
    if (
      (status === 200 || status === 404) &&
      /^application\/json(?:\s*;|$)/i.test(
        response.headers.get("content-type") ?? ""
      )
    ) {
      const body: unknown = await response.json().catch(() => null);
      if (body && typeof body === "object" && !Array.isArray(body)) {
        // Live validates its own 200 and 404 bodies before deciding whether to start.
        if (status === 404 || request.page === "live") {
          return { status, kind: "json", body };
        }
        const { matchesPage } = await import("./page-data-response");
        if (matchesPage(body, request)) {
          return { status, kind: "json", body };
        }
      }
    }
    return { status: status === 200 ? 502 : status, kind: "text", body: "" };
  } catch (error) {
    // The page reloads for a file that is gone. That is not an API failure.
    if (isChunkLoadError(error)) throw error;
    // A failed request must never look like an empty live workout.
    return { status: 503, kind: "text", body: "" };
  }
}

export async function loadExerciseData(name: string) {
  return fetchPageData(
    `/api/fitness/page-data/exercise?${new URLSearchParams({ name })}`,
    { page: "exercise", name }
  );
}

export async function loadLiveWorkoutData() {
  return fetchPageData("/api/fitness/live", { page: "live" });
}

export async function loadRoutineData(id: string) {
  return fetchPageData(
    `/api/fitness/page-data/routine?${new URLSearchParams({ id })}`,
    { page: "routine", id }
  );
}

export function loadWorkoutData(id: string) {
  const query = new URLSearchParams({ tz: readBrowserTimeZone() });
  return fetchPageData(
    `/api/fitness/workouts/${encodeURIComponent(id)}?${query}`,
    { page: "workout", id }
  );
}
