import { useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { toast } from "sonner";
import { refreshFoodLog } from "@/components/nutrition/log-batch";
import { refreshTasks } from "@/components/tasks/api";
import { beginTaskWrite, endTaskWrite } from "@/components/tasks/live-sync";
import { authQueryOptions } from "@/lib/auth/queries";
import { OUTBOX_PREFIX, type OutboxItem, outbox } from "@/lib/outbox/outbox";

/** Sends what waits when there is a connection again. Draws nothing. */
export function OutboxSender({ userId }: { userId: string }) {
  const queryClient = useQueryClient();
  useEffect(() => {
    const refreshPages = (item: Pick<OutboxItem, "kind">) =>
      void (item.kind === "task"
        ? refreshTasks(queryClient)
        : refreshFoodLog(queryClient));
    const close = outbox.open(
      userId,
      async () =>
        (
          await queryClient.fetchQuery({
            ...authQueryOptions(),
            staleTime: 0,
            retry: false,
          })
        )?.id ?? null,
      {
        onSending: (item, sending) => {
          // The Tasks page reads no list while a task is being saved.
          if (item.kind === "task") {
            (sending ? beginTaskWrite : endTaskWrite)();
          }
        },
        onSent: refreshPages,
        onRefused: (item) =>
          toast.error(`“${item.title}” was not saved: ${item.refused}`),
      }
    );
    const send = () => void outbox.flush();
    const onVisible = () => {
      if (document.visibilityState === "visible") {
        send();
      }
    };
    /** Another window of this browser added, sent or removed one. */
    const onStorage = (event: StorageEvent) => {
      if (event.key === null || event.key.startsWith(OUTBOX_PREFIX)) {
        const before = outbox.items();
        outbox.refresh();
        const left = new Set(outbox.items().map(({ id }) => id));
        const gone = before.filter(({ id }) => !left.has(id));
        for (const kind of new Set(gone.map((item) => item.kind))) {
          refreshPages({ kind });
        }
      }
    };
    window.addEventListener("online", send);
    window.addEventListener("storage", onStorage);
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      window.removeEventListener("online", send);
      window.removeEventListener("storage", onStorage);
      document.removeEventListener("visibilitychange", onVisible);
      close();
    };
  }, [queryClient, userId]);
  return null;
}
