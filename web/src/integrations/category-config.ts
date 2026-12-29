import {
  CheckSquare,
  Music,
  Dumbbell,
  Activity,
  BookOpen,
  type LucideIcon,
} from "lucide-react";
import type { IntegrationCategory } from "./types";

export type IntegrationId =
  | "todoist"
  | "github"
  | "google-calendar"
  | "spotify"
  | "hevy"
  | "strava"
  | "whoop"
  | "hardcover";

export const categoryIcons: Record<IntegrationCategory, LucideIcon> = {
  tasks: CheckSquare,
  media: Music,
  fitness: Dumbbell,
  health: Activity,
  reading: BookOpen,
};

export const categoryLabels: Record<IntegrationCategory, string> = {
  tasks: "Tasks",
  media: "Media",
  fitness: "Fitness",
  health: "Health",
  reading: "Reading",
};

export const categoryColors: Record<IntegrationCategory, string> = {
  tasks: "bg-blue-500/10 text-blue-700 dark:text-blue-400",
  media: "bg-green-500/10 text-green-700 dark:text-green-400",
  fitness: "bg-purple-500/10 text-purple-700 dark:text-purple-400",
  health: "bg-red-500/10 text-red-700 dark:text-red-400",
  reading: "bg-amber-500/10 text-amber-800 dark:text-amber-400",
};

export const integrationDescriptions: Record<IntegrationId, string> = {
  todoist:
    "Sync your tasks, projects, and labels from Todoist. Keep track of your productivity goals and manage your workflow across platforms.",
  github:
    "Count your commits, pull requests, reviews, comments and issues per day, including private repositories you choose. Kamille only reads, never stores code or commit messages, and only you see repository names.",
  "google-calendar":
    "Read the calendars you choose, from 14 days back to 56 days ahead. Kamille never changes your calendar, and only you see the events.",
  spotify:
    "See your recent listens, top tracks and artists, and playlists. Only you can see your Spotify data.",
  hevy: "Sync your strength training workouts and exercises from Hevy. Track your progress, review your training history, and analyze your lifting patterns.",
  strava:
    "Import your running, cycling, and other athletic activities from Strava. View detailed metrics, routes, and performance data in one place.",
  whoop:
    "Sync your recovery, sleep, and workout data from Whoop. Monitor your daily readiness, sleep quality, and training strain metrics.",
  hardcover:
    "Search Hardcover and keep the books you add on your Kamille shelf. Covers are stored in Kamille.",
};
