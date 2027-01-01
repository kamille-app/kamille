import { ChevronDown, Lock, MapPinPlus, Users } from "lucide-react";
import { useMemo, useRef, useState } from "react";
import { toast } from "sonner";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import { LoadFailure } from "@/components/LoadFailure";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Skeleton } from "@/components/ui/skeleton";
import { useChangeTravel, useTravel, useWorld } from "@/lib/travel/client";
import {
  type Place,
  summary,
  type Travel,
  type Visibility,
  visited,
} from "@/lib/travel/model";
import { regionAt, type World } from "@/lib/travel/world";
import { MapNote } from "./MapNote";
import { PickedNote } from "./PickedNote";
import { type Draft, PlaceDialog } from "./PlaceDialog";
import { type ListTab, TravelLists } from "./TravelLists";
import {
  type Picked,
  type Spot,
  TravelMap,
  type TravelMapHandle,
} from "./TravelMap";

const ABOUT = "A map of everywhere you've been";

const SHARING = {
  private: { label: "Only me", hint: "Nobody else sees your map.", icon: Lock },
  followers: {
    label: "Friends",
    hint: "Friends see it on your profile, without dates.",
    icon: Users,
  },
} as const;

export function TravelPage() {
  const travel = useTravel();
  const world = useWorld();
  if (travel.data && world.data) {
    return <Loaded travel={travel.data} world={world.data} />;
  }
  const failed = [travel, world].filter((query) => query.isError);
  return (
    <>
      <DocumentTitle parts={["Travel"]} />
      <PageHeader subtitle={ABOUT} title="Travel" />
      {failed.length > 0 ? (
        <LoadFailure
          onRetry={() => Promise.all(failed.map((query) => query.refetch()))}
        >
          Couldn't load your travel map.
        </LoadFailure>
      ) : (
        <Skeleton
          aria-label="Loading your map"
          className="h-[min(76vw,30rem)] rounded-[1.25rem] lg:h-[clamp(26rem,calc(100dvh-15rem),44rem)]"
          role="status"
        />
      )}
    </>
  );
}

function Loaded({ travel, world }: { travel: Travel; world: World }) {
  const change = useChangeTravel();
  const map = useRef<TravelMapHandle>(null);
  const [picked, setPicked] = useState<Picked | null>(null);
  const [adding, setAdding] = useState<"search" | Draft | null>(null);
  const [tab, setTab] = useState<ListTab>(
    travel.places.length > 0 ? "places" : "countries"
  );
  const been = useMemo(() => visited(travel), [travel]);
  const about = summary(world, travel);

  const mark = (code: string, on: boolean) =>
    void change({ do: "mark", code, on });

  const save = async (draft: Draft) => {
    const place: Place = { ...draft, id: draft.id ?? crypto.randomUUID() };
    const newCountry =
      place.country && !been.countries.has(place.country)
        ? world.countryById.get(place.country)?.name
        : null;
    setAdding(null);
    setPicked({ kind: "place", id: place.id });
    if (!draft.id) {
      setTab("places");
      map.current?.goTo(place);
    }
    if ((await change({ do: "save", place })) && !draft.id) {
      toast.success(
        newCountry
          ? `${place.name} added, and ${newCountry} is filled in`
          : `${place.name} added`
      );
    }
  };

  const remove = (place: Place) => {
    setPicked(null);
    void change({ do: "remove", id: place.id });
    toast(`${place.name} removed`, {
      action: {
        label: "Undo",
        onClick: () => void change({ do: "save", place }),
      },
    });
  };

  const pinHere = ({ latitude, longitude }: Spot) =>
    setAdding({
      name: "",
      ...regionAt(world, longitude, latitude),
      latitude: toTenth(latitude),
      longitude: toTenth(longitude),
      year: null,
      month: null,
    });

  return (
    <>
      <DocumentTitle parts={["Travel"]} />
      <PageHeader
        actions={
          <>
            <Button onClick={() => setAdding("search")}>
              <MapPinPlus aria-hidden /> Add a place
            </Button>
            <SharingMenu
              onChange={(visibility) =>
                void change({ do: "share", visibility })
              }
              visibility={travel.visibility}
            />
          </>
        }
        subtitle={about ?? ABOUT}
        title="Travel"
      />
      <div className="grid gap-4 lg:h-[clamp(26rem,calc(100dvh-15rem),44rem)] lg:grid-cols-[minmax(0,1fr)_20rem] lg:grid-rows-[minmax(0,1fr)]">
        <TravelMap
          been={been}
          boxClassName="h-[min(76vw,30rem)] lg:h-full"
          className="min-h-0"
          label="Map of the places you've been. The lists beside it have the same places."
          onPick={setPicked}
          picked={picked}
          places={travel.places}
          ref={map}
          world={world}
        >
          {picked ? (
            <PickedNote
              been={been}
              onAdd={pinHere}
              onClose={() => setPicked(null)}
              onEdit={setAdding}
              onMark={mark}
              onRemove={remove}
              picked={picked}
              travel={travel}
              world={world}
            />
          ) : about === null ? (
            <MapNote>
              <p className="font-semibold">Where have you been?</p>
              <p className="text-muted-foreground text-sm">
                Search for a place, or tap a country on the map to fill it in.
              </p>
              <Button
                className="mt-3"
                onClick={() => setAdding("search")}
                size="sm"
              >
                <MapPinPlus aria-hidden /> Add your first place
              </Button>
            </MapNote>
          ) : null}
        </TravelMap>
        <TravelLists
          been={been}
          className="max-lg:max-h-[34rem]"
          onMark={mark}
          onPlace={(place) => {
            setPicked({ kind: "place", id: place.id });
            map.current?.goTo(place);
          }}
          onTab={setTab}
          selected={picked?.kind === "place" ? picked.id : null}
          tab={tab}
          travel={travel}
          world={world}
        />
      </div>
      <PlaceDialog
        onClose={() => setAdding(null)}
        onSave={(draft) => void save(draft)}
        start={adding}
        world={world}
      />
    </>
  );
}

/** As the server stores it: to about 10 km. */
const toTenth = (degrees: number) => Math.floor(degrees * 10 + 0.5) / 10;

function SharingMenu({
  visibility,
  onChange,
}: {
  visibility: Visibility;
  onChange: (visibility: Visibility) => void;
}) {
  const { label, icon: Icon } = SHARING[visibility];
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button aria-label={`Who sees your map: ${label}`} variant="outline">
          <Icon aria-hidden /> {label}
          <ChevronDown aria-hidden className="opacity-60" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="w-72">
        <DropdownMenuLabel>Who sees your map</DropdownMenuLabel>
        <DropdownMenuRadioGroup
          onValueChange={(value) => onChange(value as Visibility)}
          value={visibility}
        >
          {(Object.keys(SHARING) as Visibility[]).map((key) => (
            <DropdownMenuRadioItem
              className="items-start"
              key={key}
              value={key}
            >
              <span>
                <span className="block font-medium">{SHARING[key].label}</span>
                <span className="block text-muted-foreground text-xs">
                  {SHARING[key].hint}
                </span>
              </span>
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
