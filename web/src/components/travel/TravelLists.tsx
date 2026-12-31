import { ChevronRight, MapPin } from "lucide-react";
import { useMemo, useState } from "react";
import { Input } from "@/components/ui/input";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import {
  count,
  type Place,
  plain,
  stateTally,
  type Travel,
  type Visited,
  when,
} from "@/lib/travel/model";
import { type Country, partName, type World } from "@/lib/travel/world";
import { cn } from "@/lib/utils";

export type ListTab = "places" | "countries";

const newestFirst = (a: Place, b: Place) =>
  (b.year ?? 0) - (a.year ?? 0) ||
  (b.month ?? 0) - (a.month ?? 0) ||
  a.name.localeCompare(b.name);

/** The same places as the map, as lists. Everything the map does works here. */
export function TravelLists({
  world,
  travel,
  been,
  tab,
  onTab,
  selected,
  onPlace,
  onMark,
  className,
}: {
  world: World;
  travel: Travel;
  been: Visited;
  tab: ListTab;
  onTab: (tab: ListTab) => void;
  selected: string | null;
  onPlace: (place: Place) => void;
  onMark: (code: string, on: boolean) => void;
  className?: string;
}) {
  const byCountry = useMemo(() => {
    const groups = new Map<string, Place[]>();
    for (const place of [...travel.places].sort(newestFirst)) {
      const name =
        (place.country && world.countryById.get(place.country)?.name) ||
        "Elsewhere";
      groups.set(name, [...(groups.get(name) ?? []), place]);
    }
    return [...groups].sort(([a], [b]) => a.localeCompare(b));
  }, [travel.places, world]);

  return (
    <Tabs
      className={cn(
        "surface-content min-h-0 gap-0 rounded-[1.25rem]",
        className
      )}
      onValueChange={(value) => onTab(value as ListTab)}
      value={tab}
    >
      <div className="p-3 pb-2">
        <TabsList className="w-full">
          <TabsTrigger value="places">
            Places <Count>{travel.places.length}</Count>
          </TabsTrigger>
          <TabsTrigger value="countries">
            Countries <Count>{been.countries.size}</Count>
          </TabsTrigger>
        </TabsList>
      </div>
      <TabsContent className="min-h-0 overflow-y-auto px-3 pb-3" value="places">
        {byCountry.length === 0 ? (
          <p className="px-2 py-6 text-center text-muted-foreground text-sm">
            Places you pin show up here. Been somewhere without a pin? Tick it
            under Countries.
          </p>
        ) : (
          byCountry.map(([country, places]) => (
            <section key={country}>
              <h3 className="px-2 pt-3 pb-1 font-semibold text-muted-foreground text-xs">
                {country}
              </h3>
              <ul>
                {places.map((place) => (
                  <li key={place.id}>
                    <button
                      aria-current={selected === place.id || undefined}
                      className={cn(
                        "flex min-h-11 w-full items-center gap-2.5 rounded-lg px-2 text-left text-sm outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring lg:min-h-9",
                        selected === place.id && "bg-accent"
                      )}
                      onClick={() => onPlace(place)}
                      type="button"
                    >
                      <MapPin
                        aria-hidden
                        className="size-4 shrink-0 text-streak"
                      />
                      <span className="min-w-0 flex-1 truncate font-medium">
                        {place.name}
                      </span>
                      <span className="metric shrink-0 text-muted-foreground text-xs">
                        {when(place)}
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            </section>
          ))
        )}
      </TabsContent>
      <TabsContent
        className="min-h-0 overflow-y-auto px-3 pb-3"
        value="countries"
      >
        <CountryList
          been={been}
          onMark={onMark}
          places={travel.places}
          world={world}
        />
      </TabsContent>
    </Tabs>
  );
}

function Count({ children }: { children: number }) {
  return children > 0 ? (
    <span className="metric text-muted-foreground text-xs">{children}</span>
  ) : null;
}

function CountryList({
  world,
  places,
  been: { countries, states },
  onMark,
}: {
  world: World;
  places: Place[];
  been: Visited;
  onMark: (code: string, on: boolean) => void;
}) {
  const [text, setText] = useState("");
  const [open, setOpen] = useState<string | null>(null);
  const asked = plain(text);
  const shown = [...world.countryById.values()].filter(
    (country) => !asked || plain(country.name).includes(asked)
  );
  const ticked = shown.filter((country) => countries.has(country.id));
  const byContinent = new Map<string, Country[]>();
  for (const country of shown) {
    if (countries.has(country.id)) continue;
    byContinent.set(country.continent, [
      ...(byContinent.get(country.continent) ?? []),
      country,
    ]);
  }
  const rest = [...byContinent].sort(([a], [b]) => a.localeCompare(b));
  const pinsIn = (kind: "country" | "region", id: string) =>
    places.filter((place) => place[kind] === id).length;

  const row = (country: Country) => {
    const { id } = country;
    const pins = pinsIn("country", id);
    const parts = world.statesOf.get(id);
    const tally = stateTally(world, states, id);
    // A pin, or a state that is ticked, already says they've been.
    const held =
      pins > 0 || (parts?.some((state) => states.has(state.id)) ?? false);
    const expanded = open === id;
    return (
      <li key={id}>
        <div className="flex min-h-11 items-center rounded-lg pr-1 hover:bg-accent lg:min-h-9">
          <label
            className={cn(
              "flex min-w-0 flex-1 items-center gap-2.5 self-stretch pl-2 text-sm",
              !held && "cursor-pointer"
            )}
          >
            <input
              checked={countries.has(id)}
              className="size-4 shrink-0 accent-primary"
              disabled={held}
              onChange={(event) => onMark(id, event.target.checked)}
              type="checkbox"
            />
            <span className="min-w-0 flex-1 truncate">{country.name}</span>
            {pins > 0 && !parts ? (
              <span className="metric shrink-0 pr-1 text-muted-foreground text-xs">
                {count(pins, "pin", "pins")}
              </span>
            ) : null}
          </label>
          {parts ? (
            <button
              aria-expanded={expanded}
              aria-label={`${country.name} by ${partName(id, 1)}`}
              className="flex min-h-9 shrink-0 items-center gap-1 rounded-md px-1.5 text-muted-foreground text-xs outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
              onClick={() => setOpen(expanded ? null : id)}
              type="button"
            >
              <span className="metric">
                {tally.been > 0 ? `${tally.been} of ${tally.of} ` : ""}
                {partName(id, tally.of)}
              </span>
              <ChevronRight
                aria-hidden
                className={cn(
                  "size-3.5 transition-transform",
                  expanded && "rotate-90"
                )}
              />
            </button>
          ) : null}
        </div>
        {expanded && parts ? (
          <ul
            aria-label={`${partName(id, 2)} of ${country.name}`}
            className="mb-2 ml-4 border-l pl-2"
          >
            {parts.map((state) => {
              const statePins = pinsIn("region", state.id);
              return (
                <li key={state.id}>
                  <label className="flex min-h-11 items-center gap-2.5 rounded-lg px-2 text-sm hover:bg-accent lg:min-h-8">
                    <input
                      checked={states.has(state.id)}
                      className="size-4 shrink-0 accent-primary"
                      disabled={statePins > 0}
                      onChange={(event) =>
                        onMark(state.id, event.target.checked)
                      }
                      type="checkbox"
                    />
                    <span className="min-w-0 flex-1 truncate">
                      {state.name}
                    </span>
                    {statePins > 0 ? (
                      <span className="metric text-muted-foreground text-xs">
                        {count(statePins, "pin", "pins")}
                      </span>
                    ) : null}
                  </label>
                </li>
              );
            })}
          </ul>
        ) : null}
      </li>
    );
  };

  return (
    <>
      <div className="sticky top-0 z-10 bg-card pb-1">
        <Input
          aria-label="Find a country"
          autoComplete="off"
          className="h-11 lg:h-9"
          id="country-filter"
          onChange={(event) => setText(event.target.value)}
          placeholder="Find a country to tick"
          type="search"
          value={text}
        />
      </div>
      {ticked.length > 0 ? (
        <section>
          <h3 className="px-2 pt-3 pb-1 font-semibold text-muted-foreground text-xs">
            Been there
          </h3>
          <ul>{ticked.map(row)}</ul>
        </section>
      ) : null}
      {rest.map(([continent, list]) => (
        <section key={continent}>
          <h3 className="px-2 pt-3 pb-1 font-semibold text-muted-foreground text-xs">
            {continent}
          </h3>
          <ul>{list.map(row)}</ul>
        </section>
      ))}
      {shown.length === 0 ? (
        <p className="px-2 py-4 text-muted-foreground text-sm">
          No country matches “{text.trim()}”.
        </p>
      ) : null}
    </>
  );
}
