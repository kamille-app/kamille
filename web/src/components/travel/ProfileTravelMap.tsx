import { useMemo, useState } from "react";
import { LoadFailure } from "@/components/LoadFailure";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Skeleton } from "@/components/ui/skeleton";
import { useSharedTravel, useWorld } from "@/lib/travel/client";
import {
  regionLabel,
  type SharedTravel,
  summary,
  visited,
} from "@/lib/travel/model";
import { countryOf, type World } from "@/lib/travel/world";
import { MapNote } from "./MapNote";
import { type Picked, TravelMap } from "./TravelMap";

const HEIGHT = "h-[min(70vw,24rem)]";

/** A friend's travel map on their profile. It has no dates and can't change. */
export default function ProfileTravelMap({
  username,
  displayName,
}: {
  username: string;
  displayName: string;
}) {
  const travel = useSharedTravel(username);
  const world = useWorld();
  const failed = [travel, world].filter((query) => query.isError);
  const ready = travel.data && world.data;
  // A map that was shared but is still empty says nothing.
  const about = ready ? summary(world.data, travel.data) : undefined;
  if (about === null) return null;
  return (
    <Card>
      <CardHeader className="px-4 sm:px-6">
        <CardTitle>Travel</CardTitle>
        {about ? <CardDescription>{about}</CardDescription> : null}
      </CardHeader>
      <CardContent className="px-4 sm:px-6">
        {ready ? (
          <Shared
            displayName={displayName}
            travel={travel.data}
            world={world.data}
          />
        ) : failed.length > 0 ? (
          <LoadFailure
            onRetry={() => Promise.all(failed.map((query) => query.refetch()))}
          >
            Couldn't load this travel map.
          </LoadFailure>
        ) : (
          <Skeleton className={`${HEIGHT} rounded-[1.25rem]`} />
        )}
      </CardContent>
    </Card>
  );
}

function Shared({
  world,
  travel,
  displayName,
}: {
  world: World;
  travel: SharedTravel;
  displayName: string;
}) {
  const [picked, setPicked] = useState<Picked | null>(null);
  const been = useMemo(() => visited(travel), [travel]);
  const countries = [...world.countryById.values()].filter((country) =>
    been.countries.has(country.id)
  );
  const note = picked && describe(world, travel, been.countries, picked);
  return (
    <>
      <TravelMap
        been={been}
        boxClassName={HEIGHT}
        label={`Map of the places ${displayName} has been. The countries are listed under it.`}
        onPick={setPicked}
        picked={note ? picked : null}
        places={travel.places}
        world={world}
      >
        {note ? (
          <MapNote onClose={() => setPicked(null)}>
            <p className="break-words pr-9 font-semibold">{note.title}</p>
            {note.text ? (
              <p className="text-muted-foreground text-sm">{note.text}</p>
            ) : null}
          </MapNote>
        ) : null}
      </TravelMap>
      <p className="mt-3 text-muted-foreground text-sm">
        {countries.map((country) => country.name).join(", ")}
      </p>
    </>
  );
}

/** Nothing for a country they haven't been to. */
function describe(
  world: World,
  travel: SharedTravel,
  countries: Set<string>,
  picked: Picked
): { title: string; text: string } | null {
  if (picked.kind === "place") {
    const place = travel.places.find((other) => other.id === picked.id);
    return place
      ? { title: place.name, text: regionLabel(world, place) }
      : null;
  }
  const id = picked.kind === "state" ? countryOf(picked.id) : picked.id;
  const country = countries.has(id) ? world.countryById.get(id) : null;
  return country
    ? {
        title: country.name,
        text: travel.places
          .filter((place) => place.country === id)
          .map((place) => place.name)
          .join(", "),
      }
    : null;
}
