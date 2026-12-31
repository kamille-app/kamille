import { onDemand } from "@/lib/on-demand";

/** The calendar behind both streak buttons. */
export const streakSheet = onDemand(() =>
  import("./StreakSheet").then((file) => file.StreakSheet)
);
