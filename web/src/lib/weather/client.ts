import type { TemperatureUnit } from "@/lib/weather/units";

/** What the Dashboard reads. Mirrors `WeatherRange` from the server. */
export type WeatherDay = {
  date: string;
  temperatureMaxC: number | null;
  temperatureMinC: number | null;
  precipitationMm: number | null;
  weatherCode: number | null;
  kind: "observed" | "forecast";
};

export type WeatherRangeResponse = {
  location: { name: string } | null;
  temperatureUnit: TemperatureUnit;
  days: WeatherDay[];
  /** The server did not wait for newer days, which will be there shortly. */
  refreshing?: true;
};

export type WeatherSettingsResponse = {
  location: { name: string; since: string } | null;
  temperatureUnit: TemperatureUnit;
};

export type PlaceOption = {
  name: string;
  region: string | null;
  latitude: number;
  longitude: number;
};

async function readJson<T>(response: Response, what: string): Promise<T> {
  if (!response.ok) {
    throw new Error(`${what} failed (${response.status})`);
  }
  return (await response.json()) as T;
}

export async function fetchWeatherRange(
  start: string,
  end: string
): Promise<WeatherRangeResponse> {
  const params = new URLSearchParams({ start, end });
  const response = await fetch(`/api/weather?${params.toString()}`, {
    credentials: "same-origin",
  });
  return readJson(response, "Loading weather");
}

const KEEP_MS = 10 * 60_000;

/** Longer than the server lets one Open-Meteo request run (8 s). */
const ASK_AGAIN_MS = 15_000;

/** Then an open page stops asking by itself until it opens again. */
const ASK_AGAIN_TIMES = 4;

type WeatherQuery = {
  state: { data?: WeatherRangeResponse; dataUpdateCount: number };
};

/** How many answers a query had when it first heard "refreshing". */
const askingSince = new WeakMap<object, number>();

function mayAskAgain(query: WeatherQuery): boolean {
  if (!query.state.data?.refreshing) {
    askingSince.delete(query);
    return false;
  }
  const answers = query.state.dataUpdateCount;
  const since = askingSince.get(query) ?? answers;
  askingSince.set(query, since);
  return answers - since < ASK_AGAIN_TIMES;
}

/**
 * How the Dashboard keeps an answer: ten minutes, or until the newer days
 * are in when the server answered before Open-Meteo did.
 */
export const weatherFreshness = {
  staleTime: (query: WeatherQuery) =>
    query.state.data?.refreshing ? ASK_AGAIN_MS : KEEP_MS,
  refetchInterval: (query: WeatherQuery) =>
    mayAskAgain(query) ? ASK_AGAIN_MS : (false as const),
};

export async function fetchWeatherSettings(): Promise<WeatherSettingsResponse> {
  const response = await fetch("/api/settings/weather", {
    credentials: "same-origin",
  });
  return readJson(response, "Loading weather settings");
}

export async function saveWeatherSettings(patch: {
  place?: { name: string; latitude: number; longitude: number };
  temperatureUnit?: TemperatureUnit;
  timeZone?: string;
}): Promise<WeatherSettingsResponse> {
  const response = await fetch("/api/settings/weather", {
    method: "PUT",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(patch),
  });
  return readJson(response, "Saving weather settings");
}

export async function clearWeatherLocation(): Promise<WeatherSettingsResponse> {
  const response = await fetch("/api/settings/weather", {
    method: "DELETE",
    credentials: "same-origin",
  });
  return readJson(response, "Removing the weather location");
}

export async function searchWeatherPlaces(
  query: string
): Promise<PlaceOption[]> {
  const params = new URLSearchParams({ q: query });
  const response = await fetch(`/api/weather/places?${params.toString()}`, {
    credentials: "same-origin",
  });
  const body = await readJson<{ places: PlaceOption[] }>(
    response,
    "Searching places"
  );
  return body.places;
}

export function placeLabel(place: PlaceOption): string {
  return place.region ? `${place.name}, ${place.region}` : place.name;
}
