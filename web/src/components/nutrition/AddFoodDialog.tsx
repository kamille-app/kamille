import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowLeft, ScanBarcode, Search, X } from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { toast } from "sonner";
import { usePhoneWidth } from "@/hooks/use-phone-width";
import { LoadFailure } from "@/components/LoadFailure";
import {
  asItem,
  itemKey,
  itemName,
  matchesQuery,
} from "@/components/nutrition/add-food";
import { AddFoodRow, AddFoodSection } from "@/components/nutrition/AddFoodRow";
import { BarcodeScanner } from "@/components/nutrition/BarcodeScanner";
import { FoodAmountForm } from "@/components/nutrition/FoodAmountForm";
import {
  countFoods,
  refreshFoodLog,
  useLogBatch,
} from "@/components/nutrition/log-batch";
import {
  PendingPhoto,
  PhotoPickerButtons,
  uploadPhotoForNewEntry,
} from "@/components/nutrition/MealPhotos";
import {
  type PickedFood,
  pickedBody,
  pickFood,
} from "@/components/nutrition/picked-foods";
import { PickedBar, PickedList } from "@/components/nutrition/PickedFoods";
import { QuickAddForm } from "@/components/nutrition/QuickAddForm";
import {
  nutritionFetch,
  type AddFoodItem,
  type FoodResult,
  type LogEntry,
  type QuickAddResult,
} from "@/components/nutrition/types";
import {
  useDayEntries,
  YesterdayCard,
} from "@/components/nutrition/YesterdayCard";
import { shortHour, WhenPicker } from "@/components/nutrition/WhenPicker";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { useKeyboardSafeSheet } from "@/hooks/use-keyboard-safe-sheet";
import { useLocalToday } from "@/hooks/use-local-today";
import { saveFailure } from "@/lib/lost-answer";
import { outbox } from "@/lib/outbox/outbox";
import { addCalendarDays } from "@/lib/nutrition/calendar";
import type { FluidUnit } from "@/lib/nutrition/fluid";
import { cn } from "@/lib/utils";

/** Which outside food databases took part in a search. */
type SearchedSource = {
  source: "usda" | "open_food_facts";
  status: "answered" | "no_answer" | "not_asked";
};

/** With the day and hour of the tap: they can be changed while it waits. */
type FoodLog = {
  readBody: () => Record<string, unknown>;
  at: { date: string; hour: number };
};

type Tab = "recent" | "recipes" | "foods" | "quick";
const TABS: Array<[Tab, string]> = [
  ["recent", "Recent"],
  ["recipes", "Recipes"],
  ["foods", "My foods"],
  ["quick", "Quick add"],
];

/** The outside databases are asked from this many characters. */
const MIN_SEARCH = 2;

/**
 * Add food: a sheet from the bottom on phones, a dialog on wider screens. It
 * starts anew each time it opens, on what was logged lately, ready to type.
 */
export function AddFoodDialog({
  open,
  onOpenChange,
  date,
  hour,
  fluidUnit = "ml",
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  date: string;
  hour: number;
  /** The unit a drink's volume is typed in. */
  fluidUnit?: FluidUnit;
}) {
  const phone = usePhoneWidth();
  const sheetStyle = useKeyboardSafeSheet(open && phone);
  const searchRef = useRef<HTMLInputElement>(null);
  /** Whether foods wait to be logged: a tap outside must not lose them. */
  const holding = useRef(false);
  return (
    <Dialog onOpenChange={onOpenChange} open={open}>
      <DialogContent
        aria-describedby={undefined}
        className={cn(
          "flex flex-col gap-0 overflow-hidden bg-background! p-0 outline-none",
          phone
            ? "top-auto bottom-0 left-0 h-[calc(100dvh-3.5rem)] w-full max-w-none translate-x-0 translate-y-0 rounded-t-[1.5rem] rounded-b-none data-[state=closed]:slide-out-to-bottom data-[state=open]:slide-in-from-bottom data-[state=closed]:zoom-out-100 data-[state=open]:zoom-in-100"
            : "h-[min(85vh,42rem)] sm:max-w-lg"
        )}
        onInteractOutside={(event) => {
          const target = event.detail.originalEvent.target as Element | null;
          if (
            holding.current ||
            target?.closest?.("[data-sonner-toaster]") != null
          ) {
            event.preventDefault();
          }
        }}
        onOpenAutoFocus={(event) => {
          event.preventDefault();
          searchRef.current?.focus();
        }}
        showCloseButton={false}
        style={sheetStyle}
      >
        <AddFoodPanel
          date={date}
          fluidUnit={fluidUnit}
          holding={holding}
          hour={hour}
          onClose={() => onOpenChange(false)}
          searchRef={searchRef}
        />
      </DialogContent>
    </Dialog>
  );
}

function AddFoodPanel({
  date,
  hour,
  fluidUnit,
  holding,
  onClose,
  searchRef,
}: {
  date: string;
  hour: number;
  fluidUnit: FluidUnit;
  holding: React.RefObject<boolean>;
  onClose: () => void;
  searchRef: React.RefObject<HTMLInputElement | null>;
}) {
  const queryClient = useQueryClient();
  const today = useLocalToday();
  const [when, setWhen] = useState({ date, hour });
  const [tab, setTab] = useState<Tab>("recent");
  const [query, setQuery] = useState("");
  const [scanning, setScanning] = useState(false);
  const [opened, setOpened] = useState<AddFoodItem | null>(null);
  const [photo, setPhoto] = useState<File | null>(null);
  const photoRef = useRef<File | null>(null);
  photoRef.current = photo;

  const [picked, setPicked] = useState<PickedFood[]>([]);
  const [reviewing, setReviewing] = useState(false);
  useEffect(() => {
    holding.current = picked.length > 0;
    if (picked.length === 0) {
      setReviewing(false);
    }
    return () => {
      holding.current = false;
    };
  }, [holding, picked]);
  const batch = useLogBatch(onClose);
  const logPicked = () => {
    try {
      batch.send({
        url: "/api/nutrition/entries/batch",
        body: {
          localDate: when.date,
          loggedHour: when.hour,
          entries: picked.map(pickedBody),
        },
        done: `Logged ${countFoods(picked.length)} to ${shortHour(when.hour)}`,
        waiting: {
          title: picked.map(({ item }) => itemName(item)).join(", "),
          note: shortHour(when.hour),
          day: when.date,
        },
      });
    } catch (error) {
      setReviewing(true);
      toast.error((error as Error).message);
    }
  };
  const takeOut = (key: string) =>
    setPicked((foods) => foods.filter((food) => food.key !== key));
  /** Picks it with this amount, in the place it has if it was picked. */
  const pick = (next: PickedFood) => {
    setPicked((foods) =>
      foods.some(({ key }) => key === next.key)
        ? foods.map((food) => (food.key === next.key ? next : food))
        : [...foods, next]
    );
    setQuery("");
    setTab("recent");
    back();
  };

  /** Held from a tap until its answer, so that a second tap logs nothing. */
  const sending = useRef(false);
  const log = useMutation({
    networkMode: "always",
    // Reads what was typed here, so that a number it cannot read shows as an
    // error like any other. A batch of one, as only a batch takes the entry's
    // id from here: sent twice, it is logged once.
    mutationFn: async ({ readBody, at }: FoodLog) => {
      const entry = readBody();
      return outbox.submit<{ entries: LogEntry[] }>({
        kind: "food",
        url: "/api/nutrition/entries/batch",
        body: {
          localDate: at.date,
          loggedHour: at.hour,
          entries: [{ ...entry, id: crypto.randomUUID() }],
        },
        title: opened ? itemName(opened) : String(entry.name || "Quick add"),
        note: shortHour(at.hour),
        day: at.date,
      });
    },
    onSuccess: async (result, { at }) => {
      const pendingPhoto = photoRef.current;
      if (result.state === "waiting") {
        onClose();
        if (pendingPhoto) {
          toast("The photo can't wait here. Add it once the food is logged.");
        }
        return;
      }
      const [saved] = result.data.entries;
      await refreshFoodLog(queryClient);
      toast.success("Food logged");
      onClose();
      if (pendingPhoto && saved) {
        // The entry is saved already; the photo uploads after the dialog
        // closes and a failure only says so.
        void uploadPhotoForNewEntry(pendingPhoto, saved.id, () =>
          queryClient.invalidateQueries({
            queryKey: ["nutrition-day", at.date],
          })
        );
      }
    },
    onError: (error: Error, { at }) => {
      sending.current = false;
      toast.error(
        saveFailure(
          error,
          "the food was logged",
          "the day before you log it again"
        )
      );
      void queryClient.invalidateQueries({
        queryKey: ["nutrition-day", at.date],
      });
    },
  });
  const send = (readBody: () => Record<string, unknown>) => {
    if (!sending.current) {
      sending.current = true;
      log.mutate({ readBody, at: when });
    }
  };

  const openItem = (item: AddFoodItem | null) => {
    setPhoto(null);
    setOpened(item);
  };
  const back = () => {
    openItem(null);
    setScanning(false);
  };
  const barcode = useMutation({
    mutationFn: (code: string) =>
      nutritionFetch<{ food: FoodResult }>(
        `/api/nutrition/foods/barcode/${code}`
      ),
    onSuccess: (result) => {
      setScanning(false);
      openItem(asItem(result.food));
    },
    onError: (error: Error) => toast.error(error.message),
  });

  const photoField = photo ? (
    <PendingPhoto file={photo} onRemove={() => setPhoto(null)} />
  ) : (
    <PhotoPickerButtons onPick={setPhoto} size="sm" />
  );
  const pickQuickAdd = (quickAdd: QuickAddResult) => {
    // Changed numbers are another key: they take the place of the old ones.
    if (openedPick) {
      takeOut(openedPick.key);
    }
    pick(pickFood({ kind: "quick_add", quickAdd }));
  };
  const others = picked.length > 0;
  const openedPick = opened
    ? picked.find(({ key }) => key === itemKey(opened))
    : undefined;
  const lists = {
    onOpen: openItem,
    pickedKeys: new Set(picked.map(({ key }) => key)),
    onPick: (item: AddFoodItem) => {
      const key = itemKey(item);
      setPicked((foods) =>
        foods.some((food) => food.key === key)
          ? foods.filter((food) => food.key !== key)
          : [...foods, pickFood(item)]
      );
    },
  };

  return (
    <>
      <header className="flex shrink-0 items-center gap-2 px-4 pt-4 pb-3">
        <DialogTitle className="min-w-0 flex-1 truncate leading-tight">
          Add to {shortHour(when.hour)}
        </DialogTitle>
        <WhenPicker
          date={when.date}
          hour={when.hour}
          onChange={setWhen}
          today={today}
        />
        <DialogClose asChild>
          <Button
            aria-label="Close"
            className="-mr-1 text-muted-foreground"
            size="icon-sm"
            type="button"
            variant="ghost"
          >
            <X />
          </Button>
        </DialogClose>
      </header>
      {opened ? (
        <Detail onBack={back} title={itemName(opened)}>
          {opened.kind === "food" ? (
            <>
              {opened.food.brand ? (
                <p className="-mt-2 text-muted-foreground text-sm">
                  {opened.food.brand}
                </p>
              ) : null}
              <FoodAmountForm
                food={opened.food}
                initial={openedPick}
                onLog={others ? undefined : send}
                onPick={
                  // A photo goes with a food that is logged by itself.
                  photo ? undefined : (amount) => pick(pickFood(opened, amount))
                }
                pending={log.isPending}
                photoField={others ? null : photoField}
              />
            </>
          ) : (
            <QuickAddForm
              fluidUnit={fluidUnit}
              initial={opened.quickAdd}
              onLog={others ? undefined : send}
              onPick={photo ? undefined : pickQuickAdd}
              pending={log.isPending}
              photoField={others ? null : photoField}
            />
          )}
        </Detail>
      ) : reviewing && others ? (
        <Detail
          onBack={() => setReviewing(false)}
          title={`${countFoods(picked.length)} to log`}
        >
          <PickedList
            foods={picked}
            onChange={(key, amount) =>
              setPicked((foods) =>
                foods.map((food) =>
                  food.key === key ? { ...food, ...amount } : food
                )
              )
            }
            onRemove={takeOut}
          />
        </Detail>
      ) : scanning ? (
        <Detail onBack={back} title="Scan a barcode">
          <BarcodeScanner
            onDetect={(code) =>
              // `onError` shows why there is no food.
              barcode.mutateAsync(code).then(
                () => true,
                () => false
              )
            }
          />
        </Detail>
      ) : (
        <>
          <div className="shrink-0 space-y-3 px-4 pb-2">
            <div className="relative">
              <Search
                aria-hidden="true"
                className="-translate-y-1/2 pointer-events-none absolute top-1/2 left-3.5 size-4 text-muted-foreground"
              />
              <Input
                aria-label="Search foods"
                autoComplete="off"
                className="h-11 rounded-full pr-12 pl-10"
                enterKeyHint="search"
                onChange={(event) => {
                  setQuery(event.target.value);
                  // The quick add form has nothing to search.
                  setTab((current) =>
                    current === "quick" ? "recent" : current
                  );
                }}
                placeholder="Search foods"
                ref={searchRef}
                value={query}
              />
              <Button
                aria-label="Scan a barcode"
                className="-translate-y-1/2 absolute top-1/2 right-1.5 text-muted-foreground active:-translate-y-1/2"
                onClick={() => setScanning(true)}
                size="icon-sm"
                type="button"
                variant="ghost"
              >
                <ScanBarcode />
              </Button>
            </div>
            <div className="-mx-4 flex gap-2 overflow-x-auto px-4 py-0.5 [scrollbar-width:none]">
              {TABS.map(([value, label]) => (
                <Button
                  aria-pressed={tab === value}
                  key={value}
                  onClick={() => {
                    setPhoto(null);
                    setTab(value);
                  }}
                  size="sm"
                  type="button"
                  variant={tab === value ? "default" : "outline"}
                >
                  {label}
                </Button>
              ))}
            </div>
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-2 pb-[max(1rem,env(safe-area-inset-bottom))]">
            {tab === "quick" ? (
              <div className="px-2 pt-1">
                <QuickAddForm
                  fluidUnit={fluidUnit}
                  onLog={others ? undefined : send}
                  onPick={photo ? undefined : pickQuickAdd}
                  pending={log.isPending}
                  photoField={others ? null : photoField}
                />
              </div>
            ) : tab === "recent" ? (
              <>
                {query.trim() ? null : (
                  <YesterdayCard
                    date={when.date}
                    hour={when.hour}
                    onLogged={others ? undefined : onClose}
                    today={today}
                  />
                )}
                <RecentAndSearch {...lists} query={query} when={when} />
              </>
            ) : (
              <OwnFoods {...lists} key={tab} query={query} tab={tab} />
            )}
          </div>
        </>
      )}
      {others && !opened && !scanning ? (
        <PickedBar
          foods={picked}
          onLog={logPicked}
          onOpen={reviewing ? undefined : () => setReviewing(true)}
          pending={batch.pending}
        />
      ) : null}
    </>
  );
}

/** One food, a quick add or the scanner, in place of the lists. */
function Detail({
  title,
  onBack,
  children,
}: {
  title: string;
  onBack: () => void;
  children: ReactNode;
}) {
  return (
    <div className="min-h-0 flex-1 space-y-3 overflow-y-auto px-4 pb-[max(1rem,env(safe-area-inset-bottom))]">
      <div className="flex items-start gap-2">
        <Button
          aria-label="Back to the list"
          autoFocus
          className="-ml-1 shrink-0"
          onClick={onBack}
          size="icon-sm"
          type="button"
          variant="ghost"
        >
          <ArrowLeft />
        </Button>
        <h3 className="min-w-0 pt-1.5 font-medium text-base leading-tight">
          {title}
        </h3>
      </div>
      {children}
    </div>
  );
}

type RowActions = {
  onOpen: (item: AddFoodItem) => void;
  /** Picks it with its last amount, or takes it out again. */
  onPick: (item: AddFoodItem) => void;
  pickedKeys: ReadonlySet<string>;
};
type ListProps = RowActions & { query: string };

/**
 * What is usual around this hour, then what was logged lately. Typing narrows
 * both down at once, and from two characters the food databases are searched
 * too.
 */
function RecentAndSearch({
  query,
  when,
  ...actions
}: ListProps & { when: { date: string; hour: number } }) {
  const typed = query.trim();
  const [debounced, setDebounced] = useState(typed);
  useEffect(() => {
    const timer = setTimeout(() => setDebounced(typed), 300);
    return () => clearTimeout(timer);
  }, [typed]);
  const searching = typed.length >= MIN_SEARCH;

  const recents = useQuery({
    queryKey: ["nutrition-recents"],
    queryFn: () =>
      nutritionFetch<{ items: AddFoodItem[] }>("/api/nutrition/foods/recents"),
  });
  const usual = useQuery({
    queryKey: ["nutrition-usual", when.date, when.hour],
    queryFn: () =>
      nutritionFetch<{ items: AddFoodItem[] }>(
        `/api/nutrition/foods/usual?date=${when.date}&hour=${when.hour}`
      ),
    // It only saves a look further down, so a failure needs no word.
    retry: false,
  });
  const search = useQuery({
    queryKey: ["nutrition-search", debounced],
    enabled: searching && debounced.length >= MIN_SEARCH,
    queryFn: () =>
      nutritionFetch<{ foods: FoodResult[]; sources?: SearchedSource[] }>(
        `/api/nutrition/foods/search?q=${encodeURIComponent(debounced)}`
      ),
  });

  // The rows come at once, so that none moves away from under a thumb.
  const day = useDayEntries(when.date);
  const dayBefore = useDayEntries(addCalendarDays(when.date, -1));
  const loading =
    recents.isPending ||
    (!typed && (usual.isPending || day.isPending || dayBefore.isPending));
  const matching = (items: AddFoodItem[] = []) =>
    loading ? [] : items.filter((item) => !typed || matchesQuery(item, typed));
  const often = matching(usual.data?.items);
  const oftenKeys = new Set(often.map(itemKey));
  const recent = matching(recents.data?.items).filter(
    (item) => !oftenKeys.has(itemKey(item))
  );
  const shown = new Set([...often, ...recent].map(itemKey));
  const waiting = searching && (search.isFetching || debounced !== typed);
  const found =
    searching && !waiting
      ? (search.data?.foods ?? [])
          .map(asItem)
          .filter((item) => !shown.has(itemKey(item)))
      : [];
  return (
    <>
      {often.length > 0 ? (
        <Rows
          {...actions}
          items={often}
          title={`Usually around ${shortHour(when.hour)}`}
        />
      ) : null}
      {recent.length > 0 ? (
        <Rows items={recent} {...actions} title="Recent" />
      ) : null}
      {searching ? (
        <>
          {found.length > 0 ? (
            <Rows
              items={found}
              {...actions}
              title={shown.size > 0 ? "More foods" : "Foods"}
            />
          ) : null}
          <div className="space-y-2 px-2 pt-2">
            {waiting ? (
              <Note>Searching...</Note>
            ) : search.isError && !search.data ? (
              <LoadFailure onRetry={search.refetch}>
                Couldn't load foods.
              </LoadFailure>
            ) : (
              <>
                <MissingSources
                  onRetry={search.refetch}
                  sources={search.data?.sources ?? []}
                />
                {found.length === 0 && shown.size === 0 ? (
                  <Note>No foods found.</Note>
                ) : null}
              </>
            )}
          </div>
        </>
      ) : recents.isError && !recents.data ? (
        <div className="px-2 pt-2">
          <LoadFailure onRetry={recents.refetch}>
            Couldn't load your recent foods.
          </LoadFailure>
        </div>
      ) : loading ? (
        <div className="px-2 pt-2">
          <Note>Loading...</Note>
        </div>
      ) : shown.size === 0 && !typed ? (
        <div className="px-2 pt-2">
          <Note>What you log shows up here. Search for your first food.</Note>
        </div>
      ) : null}
    </>
  );
}

const OWN = {
  recipes: {
    key: ["nutrition-recipe-foods"],
    url: "/api/nutrition/foods/recipes",
    title: "Your recipes",
    failed: "Couldn't load your recipes.",
    none: "No recipes yet. Add one on the Recipes tab.",
    noMatch: "No recipe of yours matches.",
  },
  foods: {
    // The same list as the My foods page has.
    key: ["nutrition-custom-foods"],
    url: "/api/nutrition/foods/custom",
    title: "My foods",
    failed: "Couldn't load your foods.",
    none: "No foods of your own yet. Add one under My foods.",
    noMatch: "No food of yours matches.",
  },
} as const;

/** The account's own recipes or foods, narrowed down by what is typed. */
function OwnFoods({
  tab,
  query,
  ...actions
}: ListProps & { tab: keyof typeof OWN }) {
  const texts = OWN[tab];
  const list = useQuery({
    queryKey: texts.key,
    queryFn: () => nutritionFetch<{ foods: FoodResult[] }>(texts.url),
  });
  const typed = query.trim();
  const items = (list.data?.foods ?? [])
    .map(asItem)
    .filter((item) => !typed || matchesQuery(item, typed));
  if (items.length > 0) {
    return <Rows items={items} {...actions} title={texts.title} />;
  }
  return (
    <div className="px-2 pt-2">
      {list.isError && !list.data ? (
        <LoadFailure onRetry={list.refetch}>{texts.failed}</LoadFailure>
      ) : (
        <Note>
          {list.isPending ? "Loading..." : typed ? texts.noMatch : texts.none}
        </Note>
      )}
    </div>
  );
}

function Rows({
  title,
  items,
  onOpen,
  onPick,
  pickedKeys,
}: RowActions & {
  title: string;
  items: AddFoodItem[];
}) {
  return (
    <AddFoodSection title={title}>
      {items.map((item) => (
        <AddFoodRow
          item={item}
          key={itemKey(item)}
          onOpen={() => onOpen(item)}
          onPick={() => onPick(item)}
          picked={pickedKeys.has(itemKey(item))}
        />
      ))}
    </AddFoodSection>
  );
}

function Note({ children }: { children: ReactNode }) {
  return <p className="text-muted-foreground text-sm">{children}</p>;
}

const SOURCE_NAMES: Record<SearchedSource["source"], string> = {
  usda: "USDA",
  open_food_facts: "Open Food Facts",
};

/** Says so when the list above may lack foods that exist. */
function MissingSources({
  sources,
  onRetry,
}: {
  sources: SearchedSource[];
  onRetry: () => unknown;
}) {
  const silent = sources.filter(({ status }) => status === "no_answer");
  if (silent.length > 0) {
    return (
      <LoadFailure onRetry={onRetry}>
        {silent.map(({ source }) => SOURCE_NAMES[source]).join(" and ")} didn't
        answer, so foods may be missing.
      </LoadFailure>
    );
  }
  return sources.some(({ status }) => status === "not_asked") ? (
    <p className="text-muted-foreground text-sm">
      That was a lot of searches, so only foods Kamille already has are shown.
      Wait a minute to search everything.
    </p>
  ) : null;
}
