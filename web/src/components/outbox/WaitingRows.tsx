import { CircleAlert, CloudUpload, X } from "lucide-react";
import { useSyncExternalStore } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { type OutboxItem, type OutboxKind, outbox } from "@/lib/outbox/outbox";
import { cn } from "@/lib/utils";

const NONE: readonly OutboxItem[] = [];

function useOutbox(): readonly OutboxItem[] {
  return useSyncExternalStore(outbox.subscribe, outbox.items, () => NONE);
}

function remove(item: OutboxItem) {
  outbox.remove(item);
  if (item.maybeSent) {
    toast("Removed here. If it had arrived already, you will still see it.");
  }
}

function Row({ item }: { item: OutboxItem }) {
  const refused = item.refused !== undefined;
  const Icon = refused ? CircleAlert : CloudUpload;
  return (
    <li className="flex min-h-11 items-center gap-2.5 py-1 pr-1.5 pl-3.5">
      <Icon
        aria-hidden="true"
        className={cn(
          "size-4 shrink-0",
          refused ? "text-destructive" : "text-muted-foreground"
        )}
      />
      <div className="min-w-0 flex-1">
        <p className="truncate font-medium text-sm">{item.title}</p>
        <p
          className={cn(
            "text-xs",
            refused ? "text-destructive" : "truncate text-muted-foreground"
          )}
        >
          {refused
            ? `Not saved: ${item.refused}`
            : ["Waiting", item.note].filter(Boolean).join(" · ")}
        </p>
      </div>
      {refused ? (
        <Button
          onClick={() => void outbox.retry(item)}
          size="sm"
          type="button"
          variant="ghost"
        >
          Try again
        </Button>
      ) : null}
      <Button
        aria-label={`Remove ${item.title}`}
        className="text-muted-foreground"
        onClick={() => remove(item)}
        size="icon-sm"
        type="button"
        variant="ghost"
      >
        <X />
      </Button>
    </li>
  );
}

function Rows({
  items,
  label,
  className,
}: {
  items: readonly OutboxItem[];
  label: string;
  className?: string;
}) {
  if (items.length === 0) {
    return null;
  }
  return (
    <ul
      aria-label={label}
      className={cn(
        "divide-y divide-dashed overflow-hidden rounded-[1.25rem] border border-dashed",
        className
      )}
    >
      {items.map((item) => (
        <Row item={item} key={item.id} />
      ))}
    </ul>
  );
}

/** What was added here and is still on its way, under the list it goes to. */
export function WaitingRows({
  kind,
  day,
  className,
}: {
  kind: OutboxKind;
  /** Only this day's, on a page that shows one day. */
  day?: string;
  className?: string;
}) {
  const items = useOutbox().filter(
    (item) =>
      item.waiting &&
      item.kind === kind &&
      (day === undefined || item.day === day)
  );
  return (
    <Rows className={className} items={items} label="Waiting to be sent" />
  );
}

/**
 * What the server turned down after it had waited. On every page: the one it
 * was added on may be another day by now.
 */
export function RefusedRows() {
  const items = useOutbox().filter((item) => item.refused !== undefined);
  // Narrow enough to stay clear of the buttons at the top right.
  return <Rows className="lg:max-w-xl" items={items} label="Not saved" />;
}
