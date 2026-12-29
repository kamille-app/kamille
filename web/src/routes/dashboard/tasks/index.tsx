import { createFileRoute, redirect } from "@tanstack/react-router";
import {
  PRODUCTIVITY_PATH,
  compactSearch,
  validateTasksSearch,
} from "@/lib/tasks/page-search";

/**
 * Tasks moved into Productivity. Old links and bookmarks, with their view
 * and task, land on the same view there.
 */
export const Route = createFileRoute("/dashboard/tasks/")({
  validateSearch: validateTasksSearch,
  beforeLoad: ({ search }) => {
    throw redirect({
      to: PRODUCTIVITY_PATH,
      search: compactSearch(search),
      replace: true,
    });
  },
});
