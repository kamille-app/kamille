import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { SettingsRow } from "@/components/settings/SettingsRow";
import { fetchOwnStorage } from "@/components/settings/StorageUsageCard";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Switch } from "@/components/ui/switch";
import {
  type AccountStorage,
  formatStorageSize,
  type StorageGroupKey,
} from "@/lib/files/storage-size";

/** The photos an archive holds so far. */
const EXPORTED_PHOTOS: readonly StorageGroupKey[] = ["meal", "progress"];

const FAILED = "Could not prepare your data. Try again later.";

async function requestArchive(photos: boolean): Promise<string> {
  const response = await fetch("/api/account/export", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ photos }),
  });
  const body = (await response.json().catch(() => null)) as {
    url?: string;
    error?: string;
  } | null;
  if (!(response.ok && body?.url)) {
    throw new Error(body?.error || FAILED);
  }
  return body.url;
}

/** Let the browser save the file, so a large archive never sits in the page. */
function save(url: string) {
  const link = document.createElement("a");
  link.href = url;
  link.download = "";
  document.body.append(link);
  link.click();
  link.remove();
}

function photosDescription(storage: AccountStorage | undefined): string {
  if (!storage) {
    return "Meal and progress photos";
  }
  const bytes = storage.groups
    .filter((group) => EXPORTED_PHOTOS.includes(group.key))
    .reduce((sum, group) => sum + group.bytes, 0);
  return bytes > 0
    ? `Meal and progress photos, about ${formatStorageSize(bytes)}`
    : "You have no meal or progress photos";
}

export function DownloadDataCard() {
  const [photos, setPhotos] = useState(true);
  const [state, setState] = useState<"idle" | "asking" | "started">("idle");
  const [error, setError] = useState<string | null>(null);
  const storage = useQuery({
    queryKey: ["account", "storage"],
    queryFn: fetchOwnStorage,
    retry: 1,
  });

  const start = async () => {
    setState("asking");
    setError(null);
    try {
      save(await requestArchive(photos));
      setState("started");
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : FAILED);
      setState("idle");
    }
  };

  return (
    <Card id="download-data">
      <CardHeader>
        <CardTitle>Download your data</CardTitle>
        <CardDescription>
          Get a zip file with your settings, tasks, food log, workouts and
          measurements. You can open the files in a spreadsheet or a text
          editor. A README in the file explains each one.
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-4 text-sm">
        <SettingsRow
          controlId="download-data-photos"
          description={photosDescription(storage.data)}
          label="Include photos"
        >
          <Switch
            checked={photos}
            id="download-data-photos"
            onCheckedChange={setPhotos}
          />
        </SettingsRow>
        <p className="text-muted-foreground">
          Books, films, recipes, social posts and WHOOP data are not in the file
          yet. Data from Strava, Spotify, Google Calendar and Apple Health is
          left out: you can get it from those services.
        </p>
        <Button
          disabled={state === "asking"}
          onClick={start}
          type="button"
          variant="outline"
        >
          {state === "asking" ? "Preparing…" : "Download my data"}
        </Button>
        {error ? (
          <p className="text-destructive" role="alert">
            {error}
          </p>
        ) : null}
        {state === "started" ? (
          <p className="text-muted-foreground" role="status">
            Your download has started. Keep your browser open until the file is
            saved. It holds private data, so keep it somewhere safe.
          </p>
        ) : null}
      </CardContent>
    </Card>
  );
}
