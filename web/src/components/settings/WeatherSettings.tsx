import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { LocateFixed, MapPin } from "lucide-react";
import { useEffect, useState } from "react";
import { toast } from "sonner";
import { LoadFailure } from "@/components/LoadFailure";
import { SettingsRow, SettingsRows } from "@/components/settings/SettingsRow";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { readBrowserTimeZone } from "@/lib/training-week/assemble";
import {
  clearWeatherLocation,
  fetchWeatherSettings,
  placeLabel,
  saveWeatherSettings,
  searchWeatherPlaces,
  type PlaceOption,
  type WeatherSettingsResponse,
} from "@/lib/weather/client";
import type { TemperatureUnit } from "@/lib/weather/units";

export const WEATHER_SETTINGS_KEY = ["weather-settings"] as const;

function useDebounced(value: string, delayMs: number): string {
  const [debounced, setDebounced] = useState(value);
  useEffect(() => {
    const timer = window.setTimeout(() => setDebounced(value), delayMs);
    return () => window.clearTimeout(timer);
  }, [value, delayMs]);
  return debounced;
}

function formatSince(day: string): string {
  const [year, month, date] = day.split("-").map(Number);
  return new Date(year, month - 1, date).toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    year: "numeric",
  });
}

export function WeatherSettings() {
  const queryClient = useQueryClient();
  const [query, setQuery] = useState("");
  const [locating, setLocating] = useState(false);
  const debounced = useDebounced(query.trim(), 300);

  const settings = useQuery({
    queryKey: WEATHER_SETTINGS_KEY,
    queryFn: fetchWeatherSettings,
  });

  const places = useQuery({
    queryKey: ["weather-places", debounced],
    queryFn: () => searchWeatherPlaces(debounced),
    enabled: debounced.length >= 2,
    staleTime: 5 * 60_000,
  });

  const onSaved = (data: WeatherSettingsResponse) => {
    queryClient.setQueryData(WEATHER_SETTINGS_KEY, data);
    queryClient.invalidateQueries({ queryKey: ["weather"] });
  };

  const save = useMutation({
    mutationFn: saveWeatherSettings,
    onSuccess: (data, patch) => {
      onSaved(data);
      if (patch.place) {
        setQuery("");
        toast.success(`Weather set to ${data.location?.name ?? "your place"}`);
      } else {
        toast.success("Temperature unit updated");
      }
    },
    onError: (error) => toast.error(error.message),
  });

  const clear = useMutation({
    mutationFn: clearWeatherLocation,
    onSuccess: (data) => {
      onSaved(data);
      toast.success("Weather location removed");
    },
    onError: (error) => toast.error(error.message),
  });

  const choosePlace = (place: PlaceOption) => {
    save.mutate({
      place: {
        name: placeLabel(place),
        latitude: place.latitude,
        longitude: place.longitude,
      },
      timeZone: readBrowserTimeZone(),
    });
  };

  const useMyLocation = () => {
    if (typeof navigator === "undefined" || !navigator.geolocation) {
      toast.error("This browser can't share its location");
      return;
    }
    setLocating(true);
    navigator.geolocation.getCurrentPosition(
      (position) => {
        setLocating(false);
        save.mutate({
          place: {
            name: "My location",
            latitude: position.coords.latitude,
            longitude: position.coords.longitude,
          },
          timeZone: readBrowserTimeZone(),
        });
      },
      () => {
        setLocating(false);
        toast.error("Couldn't get your location. Search for a city instead.");
      },
      { enableHighAccuracy: false, maximumAge: 10 * 60_000, timeout: 15_000 }
    );
  };

  const current = settings.data?.location ?? null;
  const busy = save.isPending || clear.isPending || locating;
  const results = debounced.length >= 2 ? (places.data ?? []) : [];

  return (
    <Card>
      <CardHeader className="max-md:block">
        <CardTitle className="max-md:hidden">Weather</CardTitle>
        <CardDescription>
          Daily weather on your Dashboard week, from a place you choose
        </CardDescription>
      </CardHeader>
      <CardContent>
        {settings.isError && !settings.data ? (
          <LoadFailure className="pb-4" onRetry={settings.refetch}>
            Couldn't load your weather settings.
          </LoadFailure>
        ) : null}
        <SettingsRows>
          <div
            className="flex flex-col gap-3 py-4 first:pt-0"
            data-setting="weather-location"
          >
            <div className="flex flex-col gap-3">
              <div className="min-w-0 space-y-0.5">
                <label
                  className="font-medium text-sm"
                  htmlFor="weather-location"
                >
                  Weather location
                </label>
                <p className="text-muted-foreground text-sm">
                  Only you see it. Kamille keeps it to about 10 km, and changing
                  it leaves past days as they were.
                </p>
              </div>
              {current ? (
                <div
                  className="flex min-w-0 shrink-0 items-center gap-2 text-sm"
                  data-testid="weather-current-location"
                >
                  <MapPin aria-hidden="true" className="size-4 shrink-0" />
                  <span className="min-w-0 truncate">
                    {current.name}
                    <span className="text-muted-foreground">
                      {" "}
                      · since {formatSince(current.since)}
                    </span>
                  </span>
                  <Button
                    disabled={busy}
                    onClick={() => clear.mutate()}
                    size="sm"
                    variant="ghost"
                  >
                    Remove
                  </Button>
                </div>
              ) : !settings.data ? null : (
                <p className="shrink-0 text-muted-foreground text-sm">
                  Not set
                </p>
              )}
            </div>
            <div className="flex flex-col gap-2 sm:flex-row">
              <Input
                autoComplete="off"
                className="sm:max-w-sm"
                disabled={busy}
                id="weather-location"
                onChange={(event) => setQuery(event.target.value)}
                placeholder={
                  current ? "Search for another city" : "Search for a city"
                }
                type="search"
                value={query}
              />
              <Button
                disabled={busy}
                onClick={useMyLocation}
                type="button"
                variant="outline"
              >
                <LocateFixed aria-hidden="true" />
                {locating ? "Finding you…" : "Use my location"}
              </Button>
            </div>
            {debounced.length >= 2 ? (
              <ul
                aria-label="Matching places"
                className="flex flex-col divide-y rounded-md border sm:max-w-sm"
              >
                {places.isLoading ? (
                  <li className="px-3 py-2 text-muted-foreground text-sm">
                    Searching…
                  </li>
                ) : places.isError ? (
                  <li className="px-3 py-2 text-muted-foreground text-sm">
                    Place search isn't working right now.
                  </li>
                ) : results.length === 0 ? (
                  <li className="px-3 py-2 text-muted-foreground text-sm">
                    No places match “{debounced}”.
                  </li>
                ) : (
                  results.map((place) => (
                    <li
                      key={`${place.latitude},${place.longitude},${place.name}`}
                    >
                      <button
                        className="flex w-full flex-col items-start px-3 py-2 text-left text-sm hover:bg-accent disabled:opacity-65"
                        disabled={busy}
                        onClick={() => choosePlace(place)}
                        type="button"
                      >
                        <span>{place.name}</span>
                        {place.region ? (
                          <span className="text-muted-foreground text-xs">
                            {place.region}
                          </span>
                        ) : null}
                      </button>
                    </li>
                  ))
                )}
              </ul>
            ) : null}
          </div>
          <SettingsRow
            controlId="weather-temperature-unit"
            description="How temperatures show on your Dashboard"
            label="Temperature unit"
          >
            <Select
              disabled={!settings.data || busy}
              onValueChange={(value) =>
                save.mutate({ temperatureUnit: value as TemperatureUnit })
              }
              // Empty is no choice, and shows the placeholder.
              value={settings.data?.temperatureUnit ?? ""}
            >
              <SelectTrigger
                className="w-[200px]"
                id="weather-temperature-unit"
              >
                <SelectValue
                  placeholder={settings.isError ? "Not loaded" : "Loading…"}
                />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="f">Fahrenheit (°F)</SelectItem>
                <SelectItem value="c">Celsius (°C)</SelectItem>
              </SelectContent>
            </Select>
          </SettingsRow>
        </SettingsRows>
      </CardContent>
    </Card>
  );
}
