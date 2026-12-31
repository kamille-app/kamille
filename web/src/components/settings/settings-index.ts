import {
  BadgeCheck,
  Bell,
  Bot,
  CloudSun,
  Dumbbell,
  Plug,
  Users,
} from "lucide-react";
import {
  pageForPath,
  searchSections,
  type SectionEntry,
  type SectionGroup,
  type SectionPage,
  type SectionSearchResult,
} from "@/components/section-nav/section-index";
import { formatStorageSize } from "@/lib/files/storage-size";
import { UPLOAD_LIMITS } from "@/lib/limits";

/**
 * One place that lists every Settings page and the settings on it.
 * The side nav, its search box and the phone menu all read from here,
 * so a new setting only needs an entry below to become searchable.
 */

export type SettingsEntry = SectionEntry;
export type SettingsPage = SectionPage;
export type SettingsGroup = SectionGroup;
export type SettingsSearchResult = SectionSearchResult;

export const SETTINGS_GROUPS: SettingsGroup[] = [
  {
    id: "you",
    label: "You",
    pages: [
      {
        id: "account",
        label: "Account",
        description: "Profile, email and password",
        to: "/dashboard/settings/account",
        icon: BadgeCheck,
        entries: [
          {
            anchor: "account-profile",
            label: "Profile information",
            description: "Name, username and profile picture",
            keywords: ["name", "first name", "last name", "avatar", "photo"],
          },
          {
            anchor: "profile-picture-visibility",
            label: "Public profile picture",
            description:
              "Show your profile picture to everyone, or only to you",
            keywords: ["avatar", "photo", "privacy"],
          },
          {
            anchor: "username",
            label: "Username",
            keywords: ["handle"],
          },
          {
            anchor: "new-email",
            label: "Email",
            description: "Change the email address you sign in with",
            keywords: ["address", "login"],
          },
          {
            anchor: "change-password",
            label: "Change password",
            description: "Update your password to keep your account secure",
            keywords: ["security", "login"],
            needsPassword: true,
          },
          {
            anchor: "sign-out-elsewhere",
            label: "Sign out everywhere else",
            description: "End every other browser and the phone app",
            keywords: [
              "sessions",
              "revoke",
              "devices",
              "log out",
              "stolen",
              "security",
            ],
          },
          {
            anchor: "account-storage",
            label: "Storage",
            description: `How much of your ${formatStorageSize(UPLOAD_LIMITS.storedBytes)} your photos and files use`,
            keywords: ["files", "photos", "uploads", "space", "limit", "full"],
          },
          {
            anchor: "download-data",
            label: "Download your data",
            description: "Get a zip file with your data and photos",
            keywords: ["export", "archive", "backup", "takeout", "csv", "copy"],
          },
          {
            anchor: "privacy-and-terms",
            label: "Privacy and your data",
            description: "Privacy, terms and deleting your account",
            keywords: ["privacy", "terms", "delete account", "data", "legal"],
          },
        ],
      },
      {
        id: "notifications",
        label: "Notifications",
        description: "Emails Kamille sends you",
        to: "/dashboard/settings/notifications",
        icon: Bell,
        entries: [
          {
            anchor: "email-friends",
            label: "Friends",
            description: "Email when someone adds you as a friend",
            keywords: ["email", "friends"],
          },
          {
            anchor: "email-likes",
            label: "Likes on your activities",
            description: "Email when someone likes one of your activities",
            keywords: ["email"],
          },
          {
            anchor: "email-comments",
            label: "Comments on your activities",
            description:
              "Email when someone comments on one of your activities",
            keywords: ["email"],
          },
          {
            anchor: "email-sync-failures",
            label: "Sync failures",
            description: "Email when an integration sync fails",
            keywords: ["email", "strava", "hevy", "whoop", "error"],
          },
          {
            anchor: "email-check-in",
            label: "Weekly check-in",
            description:
              "Email when your weekly nutrition check-in is ready to review",
            keywords: ["email", "nutrition", "targets", "calories"],
          },
          {
            anchor: "summary-email",
            label: "Summary email",
            description:
              "Daily, weekly, and monthly emails can be combined. They arrive at 7:00 in your timezone",
            keywords: ["digest", "recap", "weekly", "daily", "monthly"],
          },
        ],
      },
      {
        id: "weather",
        label: "Weather",
        description: "Your weather location and temperature unit",
        to: "/dashboard/settings/weather",
        icon: CloudSun,
        entries: [
          {
            anchor: "weather-location",
            label: "Weather location",
            description: "The city your Dashboard shows daily weather for",
            keywords: ["city", "forecast", "temperature", "location", "place"],
          },
          {
            anchor: "weather-temperature-unit",
            label: "Temperature unit",
            description: "Fahrenheit or Celsius",
            keywords: ["fahrenheit", "celsius", "units", "degrees"],
          },
        ],
      },
    ],
  },
  {
    id: "training",
    label: "Training",
    pages: [
      {
        id: "fitness",
        label: "Fitness",
        description: "Units and workout preferences",
        to: "/dashboard/settings/fitness",
        icon: Dumbbell,
        entries: [
          {
            anchor: "fitness-weight-unit",
            label: "Weight unit",
            description: "Kilograms or pounds",
            keywords: ["kg", "lbs", "units"],
          },
          {
            anchor: "fitness-distance-unit",
            label: "Distance unit",
            description: "Kilometers or miles",
            keywords: ["km", "mi", "units"],
          },
          {
            anchor: "fitness-elevation-unit",
            label: "Elevation unit",
            description: "Meters or feet",
            keywords: ["m", "ft", "units"],
          },
          {
            anchor: "hevy-send-workouts",
            label: "Send workouts to Hevy",
            description: "Copy finished workouts to your Hevy account",
            keywords: ["hevy", "export", "copy", "sync", "share"],
          },
        ],
      },
      {
        id: "social",
        label: "Social",
        description: "Profile, sharing and friends",
        to: "/dashboard/settings/social",
        icon: Users,
        entries: [
          {
            anchor: "social-visibility",
            label: "Profile visibility",
            description: "Public, or only friends see your activity",
            keywords: ["privacy", "private", "public"],
          },
          {
            anchor: "bio",
            label: "Bio",
            keywords: ["about", "profile"],
          },
          { anchor: "location", label: "Location", keywords: ["city"] },
          { anchor: "website", label: "Website", keywords: ["link", "url"] },
          {
            anchor: "watch-sharing",
            label: "Movies & TV sharing",
            description: "Who sees the films and shows you watch",
            keywords: [
              "movies",
              "tv",
              "shows",
              "films",
              "watching",
              "feed",
              "sharing",
              "privacy",
            ],
          },
          {
            anchor: "music-sharing",
            label: "Music sharing",
            description:
              "Show songs you add to your public playlists in the Feed",
            keywords: [
              "spotify",
              "playlist",
              "songs",
              "music",
              "feed",
              "sharing",
              "privacy",
            ],
          },
          {
            anchor: "recipe-sharing",
            label: "Recipe sharing",
            description: "Who sees the recipes you write",
            keywords: ["recipes", "friends", "cooking", "privacy"],
          },
          {
            anchor: "friends",
            label: "Friends",
            description: "Your friends, and unfriend",
            keywords: [
              "friends",
              "unfriend",
              "remove",
              "add friend",
              "find people",
              "search",
            ],
          },
          {
            anchor: "friend-requests",
            label: "Friend requests",
            description: "Requests you've received and sent",
            keywords: ["friends", "accept", "decline"],
          },
          {
            anchor: "blocked-people",
            label: "Blocked people",
            description: "Who you blocked, and unblock",
            keywords: ["block", "unblock", "privacy", "hide", "safety"],
          },
        ],
      },
    ],
  },
  {
    id: "connections",
    label: "Connections",
    pages: [
      {
        id: "connectors",
        label: "AI connectors",
        description: "Connect Claude, ChatGPT and other AI apps",
        to: "/dashboard/settings/connectors",
        icon: Bot,
        entries: [
          {
            anchor: "connectors-mcp-server",
            label: "MCP server",
            description: "Server address and setup for each AI app",
            keywords: ["mcp", "claude", "chatgpt", "grok", "url", "setup"],
          },
          {
            anchor: "connectors-signed-in-apps",
            label: "Signed-in apps",
            description: "AI apps connected with OAuth",
            keywords: ["oauth", "revoke", "claude", "chatgpt"],
          },
          {
            anchor: "connectors-tokens",
            label: "Connector tokens",
            description: "API tokens for AI apps",
            keywords: ["api", "token", "key"],
          },
        ],
      },
      {
        id: "integrations",
        label: "Integrations",
        description: "Connected services and sync history",
        to: "/dashboard/integrations",
        icon: Plug,
        external: true,
        entries: [
          {
            anchor: "",
            label: "Integrations",
            description: "Connect a service or check recent syncs",
            keywords: ["strava", "hevy", "whoop", "todoist", "spotify", "sync"],
          },
        ],
      },
    ],
  },
];

export const SETTINGS_PAGES: SettingsPage[] = SETTINGS_GROUPS.flatMap(
  (group) => group.pages
);

/** The Settings page that a path belongs to, if any. */
export function settingsPageForPath(path: string): SettingsPage | undefined {
  return pageForPath(path, SETTINGS_PAGES);
}

/**
 * Finds settings whose label, description, keywords or page name match
 * every word of the query. Label matches come first. An account without a
 * password does not get the results that its pages have no place for.
 */
export function searchSettings(
  query: string,
  { hasPassword }: { hasPassword: boolean }
): SettingsSearchResult[] {
  return searchSections(query, SETTINGS_GROUPS).filter(
    ({ entry }) => hasPassword || !entry.needsPassword
  );
}
