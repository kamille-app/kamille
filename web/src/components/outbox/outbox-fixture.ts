import type {
  DayResponse,
  LogEntry,
  NutritionProfile,
  ProfileResponse,
  WeekResponse,
} from "@/components/nutrition/types";
import { OUTBOX_PREFIX, type OutboxItem } from "@/lib/outbox/outbox";
import type { TaskItem, TaskProject } from "@/lib/tasks/types";

/** Made-up data for the previews of what waits to be sent. */
export const FIXTURE_DAY = "2026-12-23";
export const FIXTURE_USER = "preview";

const targets = {
  caloriesKcal: 2100,
  proteinG: 140,
  carbsG: 230,
  fatG: 70,
  fiberG: 30,
};

const profile: NutritionProfile = {
  sex: "female",
  birthYear: 1992,
  heightCm: 168,
  activityLevel: "moderate",
  initialExpenditureKcal: null,
  checkinDayOfWeek: 1,
  minValidDayKcal: 500,
  timelineStartHour: 6,
  timelineEndHour: 22,
};

export const profileFixture: ProfileResponse = {
  profile,
  goal: null,
  program: null,
  prefill: { weightKg: null, heightCm: null, weightUnit: "kg" },
};

function entry(
  id: string,
  foodName: string,
  loggedHour: number,
  caloriesKcal: number
): LogEntry {
  return {
    id,
    localDate: FIXTURE_DAY,
    loggedHour,
    loggedMinute: 0,
    entryKind: "quick_add",
    foodId: null,
    foodName,
    brand: null,
    servingLabel: null,
    servingQuantity: 1,
    gramWeight: null,
    caloriesKcal,
    proteinG: 20,
    carbsG: 45,
    fatG: 12,
    fiberG: 6,
  };
}

export const dayFixture: DayResponse = {
  date: FIXTURE_DAY,
  profile,
  goal: null,
  program: null,
  status: "normal",
  notes: null,
  weightUnit: "kg",
  weighInKg: null,
  totals: {
    caloriesKcal: 930,
    proteinG: 40,
    carbsG: 90,
    fatG: 24,
    fiberG: 12,
  },
  fluid: {
    unit: "ml",
    goalMl: 2500,
    waterMl: 750,
    drinksMl: 250,
    totalMl: 1000,
    water: [],
  },
  entries: [
    entry("e1", "Oats with berries", 8, 380),
    entry("e2", "Lentil soup", 13, 550),
  ],
  photos: [],
  foodPictures: {},
};

export const weekFixture: WeekResponse = {
  start: "2026-12-21",
  days: [21, 22, 23, 24, 25, 26, 27].map((day) => ({
    date: `2026-12-${day}`,
    caloriesKcal: day < 23 ? 1950 : day === 23 ? 930 : 0,
    targets,
  })),
};

const INBOX = "11111111-1111-4111-8111-111111111111";
const HOME = "22222222-2222-4222-8222-222222222222";

function project(
  id: string,
  name: string,
  overrides: Partial<TaskProject> = {}
): TaskProject {
  return {
    id,
    parentProjectId: null,
    name,
    description: "",
    color: "charcoal",
    viewStyle: "list",
    childOrder: 0,
    defaultOrder: 0,
    isInbox: false,
    isFavorite: false,
    isCollapsed: false,
    isArchived: false,
    openTaskCount: 1,
    createdAt: "2026-12-01T00:00:00.000Z",
    updatedAt: "2026-12-01T00:00:00.000Z",
    version: 1,
    ...overrides,
  };
}

export const projectFixtures = [
  project(INBOX, "Inbox", { isInbox: true }),
  project(HOME, "Home", { color: "blue", childOrder: 1 }),
];

function task(id: string, content: string, projectId: string): TaskItem {
  return {
    id,
    projectId,
    sectionId: null,
    parentTaskId: null,
    content,
    description: "",
    priority: 1,
    labels: [],
    due: {
      date: FIXTURE_DAY,
      time: null,
      timezone: null,
      string: FIXTURE_DAY,
      isRecurring: false,
      lang: "en",
    },
    deadline: null,
    duration: null,
    childOrder: 1,
    dayOrder: -1,
    isCollapsed: false,
    isUncompletable: false,
    checked: false,
    completedAt: null,
    createdAt: "2026-12-01T00:00:00.000Z",
    updatedAt: "2026-12-01T00:00:00.000Z",
    version: 1,
    subtasks: { total: 0, done: 0 },
    commentCount: 0,
  };
}

export const taskFixtures = [
  task("t1", "Water the plants", HOME),
  task("t2", "Book a dentist appointment", INBOX),
];

const saves: Array<Partial<OutboxItem> & Pick<OutboxItem, "kind" | "title">> = [
  { kind: "water", title: "250 ml of water", note: "4:40 PM" },
  { kind: "food", title: "Banana, Greek yogurt", note: "4 PM" },
  { kind: "food", title: "Quick add", note: "5 PM" },
  { kind: "task", title: "Buy printer paper", note: "Inbox" },
  { kind: "task", title: "Call the landlord about the heating", note: "Home" },
];

const refusals: typeof saves = [
  {
    kind: "task",
    title: "Measure the window",
    refused: "That project doesn't exist anymore.",
  },
  {
    kind: "food",
    title: "Rice bowl",
    refused: "This has waited for more than a week.",
  },
];

/** Puts them where the app keeps them. Returns how to take them out again. */
export function storeOutboxFixture(refused: boolean): () => void {
  const clear = () => {
    for (const key of Object.keys(localStorage)) {
      if (key.startsWith(`${OUTBOX_PREFIX}${FIXTURE_USER}.`)) {
        localStorage.removeItem(key);
      }
    }
  };
  clear();
  for (const [index, save] of (refused
    ? [...saves, ...refusals]
    : saves
  ).entries()) {
    const item: OutboxItem = {
      id: `save-${index}`,
      userId: FIXTURE_USER,
      order: index,
      addedAt: Date.now(),
      url: "/preview",
      body: {},
      day: FIXTURE_DAY,
      waiting: save.refused === undefined,
      maybeSent: false,
      serverErrors: 0,
      ...save,
    };
    localStorage.setItem(
      `${OUTBOX_PREFIX}${FIXTURE_USER}.${item.id}`,
      JSON.stringify(item)
    );
  }
  return clear;
}
