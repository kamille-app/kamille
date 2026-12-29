/** Fictional entries for the public demo. Only the last task on each day is editable. */
export type DiaryDay = {
  weekday: string;
  date: number;
  scene: "river" | "gym" | "bike" | "rest" | "trail" | "lifting" | "walk";
  title: string;
  story: (taskDone: boolean) => string;
  sleep: string;
  recovery: string;
  protein: string;
  activity: {
    service: "Strava" | "Hevy" | "Hardcover";
    title: string;
    time: string;
    detail: string;
  };
  artist: "Nina Simone" | "Freddie Mercury";
  listening: string;
  task: string;
  totalTasks: number;
  taskDone: boolean;
};

export type Moment = "sleep" | "activity" | "music" | "task";

export const days: DiaryDay[] = [
  {
    weekday: "Tuesday",
    date: 12,
    scene: "river",
    title: "A run by the river",
    story: () =>
      "Sophie ran 5.2 km in 28 minutes, then cooled down to Nina Simone.",
    sleep: "7h 52m",
    recovery: "87%",
    protein: "113 g",
    activity: {
      service: "Strava",
      title: "Run along the river",
      time: "8:14 AM",
      detail: "5.2 km · 28 min",
    },
    artist: "Nina Simone",
    listening: "Cooling down · 8:42 AM",
    task: "Pick up fresh pasta",
    totalTasks: 6,
    taskDone: false,
  },
  {
    weekday: "Wednesday",
    date: 13,
    scene: "gym",
    title: "An evening at the gym",
    story: (done) =>
      done
        ? "A 45-minute upper body session and all four things off the list."
        : "A 45-minute upper body session and three things off the list.",
    sleep: "7h 50m",
    recovery: "74%",
    protein: "122 g",
    activity: {
      service: "Hevy",
      title: "Upper body",
      time: "6:10 PM",
      detail: "45 min",
    },
    artist: "Freddie Mercury",
    listening: "On the way to the gym",
    task: "Pack tomorrow’s lunch",
    totalTasks: 4,
    taskDone: false,
  },
  {
    weekday: "Thursday",
    date: 14,
    scene: "bike",
    title: "Out on two wheels",
    story: (done) =>
      done
        ? "Sophie rode 19.6 km in 55 minutes. All four of her tasks are done."
        : "Sophie rode 19.6 km in 55 minutes. Three of her four tasks are done.",
    sleep: "8h 05m",
    recovery: "81%",
    protein: "102 g",
    activity: {
      service: "Strava",
      title: "Bike ride",
      time: "4:30 PM",
      detail: "19.6 km · 55 min",
    },
    artist: "Nina Simone",
    listening: "After the ride",
    task: "Top up the tires",
    totalTasks: 4,
    taskDone: true,
  },
  {
    weekday: "Friday",
    date: 15,
    scene: "rest",
    title: "A slower Friday",
    story: () =>
      "After 6½ hours of sleep, Sophie took a rest day with coffee and a book.",
    sleep: "6h 30m",
    recovery: "55%",
    protein: "114 g",
    activity: {
      service: "Hardcover",
      title: "Coffee and a book",
      time: "10:15 AM",
      detail: "Reading",
    },
    artist: "Nina Simone",
    listening: "Over breakfast",
    task: "Charge the watch",
    totalTasks: 3,
    taskDone: false,
  },
  {
    weekday: "Saturday",
    date: 16,
    scene: "trail",
    title: "Up into the hills",
    story: () =>
      "Sophie covered 10.1 km in 62 minutes on her longest run of the week.",
    sleep: "8h 40m",
    recovery: "79%",
    protein: "120 g",
    activity: {
      service: "Strava",
      title: "Trail run",
      time: "8:20 AM",
      detail: "10.1 km · 62 min",
    },
    artist: "Freddie Mercury",
    listening: "On the trail",
    task: "Fill the water bottle",
    totalTasks: 2,
    taskDone: true,
  },
  {
    weekday: "Sunday",
    date: 17,
    scene: "lifting",
    title: "Back to the gym",
    story: () =>
      "A 45-minute leg session rounded out 90 minutes of lifting this week.",
    sleep: "8h 15m",
    recovery: "89%",
    protein: "125 g",
    activity: {
      service: "Hevy",
      title: "Lower body",
      time: "10:30 AM",
      detail: "45 min",
    },
    artist: "Freddie Mercury",
    listening: "Warming up",
    task: "Plan Monday’s meals",
    totalTasks: 2,
    taskDone: false,
  },
  {
    weekday: "Monday",
    date: 18,
    scene: "walk",
    title: "The long way home",
    story: () =>
      "Sophie finished the week with a 3.1 km walk along the river at dusk.",
    sleep: "7h 45m",
    recovery: "72%",
    protein: "110 g",
    activity: {
      service: "Strava",
      title: "Evening walk",
      time: "7:20 PM",
      detail: "3.1 km · 35 min",
    },
    artist: "Nina Simone",
    listening: "On the walk",
    task: "Return the library book",
    totalTasks: 7,
    taskDone: false,
  },
];
