import { useQuery } from "@tanstack/react-query";
import { StorageBar } from "@/components/storage/StorageBar";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import {
  COUNTED_STORAGE_GROUPS,
  formatStorageSize,
  STORAGE_GROUP_LABELS,
  storageItemCount,
  storageLevel,
  storagePercent,
  type AccountStorage,
  type StorageGroup,
} from "@/lib/files/storage-size";

export async function fetchOwnStorage(): Promise<AccountStorage> {
  const response = await fetch("/api/account/storage");
  if (!response.ok) {
    throw new Error(`Request failed (${response.status})`);
  }
  const body = (await response.json()) as { storage: AccountStorage };
  return body.storage;
}

/**
 * "1.2 GB of 5 GB used" for the signed-in person, with the split. Loads on
 * its own, so a slow or failed read leaves the rest of the page alone.
 */
export function StorageUsageCard() {
  const storage = useQuery({
    queryKey: ["account", "storage"],
    queryFn: fetchOwnStorage,
    retry: 1,
  });
  return (
    <Card id="account-storage">
      <CardHeader>
        <CardTitle>Storage</CardTitle>
        <CardDescription>Photos and files you keep in Kamille.</CardDescription>
      </CardHeader>
      <CardContent className="text-sm">
        {storage.isError ? (
          <p className="text-muted-foreground">
            Could not load your storage right now. Try again later.
          </p>
        ) : storage.data ? (
          <StorageUsage storage={storage.data} />
        ) : (
          <p className="text-muted-foreground">Loading storage…</p>
        )}
      </CardContent>
    </Card>
  );
}

function GroupLine({ group }: { group: StorageGroup }) {
  return (
    <li className="flex items-baseline justify-between gap-4">
      <span className="min-w-0">
        {STORAGE_GROUP_LABELS[group.key]}
        <span className="text-muted-foreground">
          {" "}
          · {storageItemCount(group.key, group.files)}
        </span>
      </span>
      <span className="shrink-0 text-muted-foreground tabular-nums">
        {formatStorageSize(group.bytes)}
      </span>
    </li>
  );
}

export function StorageUsage({ storage }: { storage: AccountStorage }) {
  const level = storageLevel(storage);
  if (level === "empty") {
    return (
      <p className="text-muted-foreground">
        Nothing stored yet. You can keep up to{" "}
        {formatStorageSize(storage.limitBytes)} of photos and files.
      </p>
    );
  }
  const counted = storage.groups.filter((group) =>
    COUNTED_STORAGE_GROUPS.includes(group.key)
  );
  const notCounted = storage.groups.filter(
    (group) => !COUNTED_STORAGE_GROUPS.includes(group.key)
  );
  return (
    <div className="space-y-4">
      <div className="space-y-2">
        <div className="flex flex-wrap items-baseline justify-between gap-x-4">
          <p className="font-medium">
            {formatStorageSize(storage.usedBytes)} of{" "}
            {formatStorageSize(storage.limitBytes)} used
          </p>
          <p className="text-muted-foreground tabular-nums">
            {storagePercent(storage)}%
          </p>
        </div>
        <StorageBar storage={storage} />
        {level === "full" ? (
          <p className="text-destructive" role="status">
            Your storage is full, so new photos can’t be uploaded. Delete some
            photos you no longer need to make room.
          </p>
        ) : level === "nearly-full" ? (
          <p className="text-warning" role="status">
            Your storage is almost full. When it is, new photos can’t be
            uploaded until you delete some.
          </p>
        ) : null}
      </div>
      {counted.length > 0 ? (
        <ul className="space-y-1.5">
          {counted.map((group) => (
            <GroupLine group={group} key={group.key} />
          ))}
        </ul>
      ) : null}
      {notCounted.length > 0 ? (
        <div className="space-y-1.5">
          <p className="text-muted-foreground text-xs">
            Not counted toward your {formatStorageSize(storage.limitBytes)}:
          </p>
          <ul className="space-y-1.5">
            {notCounted.map((group) => (
              <GroupLine group={group} key={group.key} />
            ))}
          </ul>
        </div>
      ) : null}
    </div>
  );
}
