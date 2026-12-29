import type { WeatherDay } from "@/lib/weather/client";
import { weatherLabel } from "@/lib/weather/codes";
import { displayTemperature, type TemperatureUnit } from "@/lib/weather/units";

/** "Rain, high 45°, low 32°", or null when the day has no temperatures. */
export function weatherSummary(
  day: WeatherDay,
  unit: TemperatureUnit
): { high: number | null; low: number | null; text: string } | null {
  const high = displayTemperature(day.temperatureMaxC, unit);
  const low = displayTemperature(day.temperatureMinC, unit);
  if (high == null && low == null) {
    return null;
  }
  const symbol = unit === "f" ? "°F" : "°C";
  const parts = [weatherLabel(day.weatherCode)];
  if (high != null) {
    parts.push(`high ${high}${symbol}`);
  }
  if (low != null) {
    parts.push(`low ${low}${symbol}`);
  }
  if (day.precipitationMm != null && day.precipitationMm >= 0.1) {
    parts.push(
      unit === "f"
        ? `${(day.precipitationMm / 25.4).toFixed(2)} in`
        : `${day.precipitationMm.toFixed(1)} mm`
    );
  }
  const text = parts.join(", ");
  return {
    high,
    low,
    text: day.kind === "forecast" ? `Forecast: ${text}` : text,
  };
}
