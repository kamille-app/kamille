import {
  type InfiniteData,
  useInfiniteQuery,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import {
  Bell,
  CircleAlert,
  CircleCheck,
  ClipboardCheck,
  Heart,
  MessageCircle,
  Plug,
  ShieldAlert,
  UserCheck,
  UserPlus,
  type LucideIcon,
} from "lucide-react";
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
} from "react";
import { toast } from "sonner";
import { startSync } from "@/components/integrations/start-sync";
import { formatAppDate, formatAppDateShort } from "@/lib/datetime";
import type { BellNotificationKind } from "@/lib/notifications/events";
import type {
  NotificationItem,
  NotificationListResponse,
  UnreadCountResponse,
} from "@/lib/notifications/view";
import { cn } from "@/lib/utils";

const UNREAD_KEY = ["notifications", "unread-count"] as const;
const LIST_KEY = ["notifications", "list"] as const;
const PAGE_SIZE = 20;
export const NOTIFICATION_UNREAD_POLL_MS = 60_000;

const MINUTE_MS = 60_000;
const HOUR_MS = 60 * MINUTE_MS;
const DAY_MS = 24 * HOUR_MS;

const focusRing =
  "outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/40";

type ListCache = InfiniteData<NotificationListResponse, string | null>;
type Tone = "neutral" | "error" | "like" | "warn" | "success" | "social";
type PendingAction = "accept" | "decline" | "retry";

type PanelLayout = {
  shift: number;
  width: number;
};

const KIND_PRESENTATION: Record<
  BellNotificationKind,
  { icon: LucideIcon; tone: Tone }
> = {
  syncFailures: { icon: CircleAlert, tone: "error" },
  comments: { icon: MessageCircle, tone: "social" },
  followRequests: { icon: UserPlus, tone: "social" },
  likes: { icon: Heart, tone: "like" },
  reconnectNeeded: { icon: Plug, tone: "warn" },
  follows: { icon: UserCheck, tone: "neutral" },
  importFinished: { icon: CircleCheck, tone: "success" },
  checkInReady: { icon: ClipboardCheck, tone: "success" },
  moderation: { icon: ShieldAlert, tone: "warn" },
};

const TONE_CLASS: Record<Tone, string> = {
  neutral: "border-border bg-muted text-muted-foreground",
  error: "border-destructive/30 bg-destructive/10 text-destructive",
  like: "border-destructive/25 bg-destructive/10 text-destructive",
  warn: "border-[color-mix(in_oklch,var(--chart-3)_28%,transparent)] bg-[color-mix(in_oklch,var(--chart-3)_14%,transparent)] text-warning",
  success:
    "border-[color-mix(in_oklch,var(--chart-2)_28%,transparent)] bg-[color-mix(in_oklch,var(--chart-2)_14%,transparent)] text-success",
  social: "border-primary/30 bg-primary/14 text-primary",
};

/** Poll while the tab is visible. A hidden tab returns false so the interval stops. */
export function notificationUnreadRefetchInterval(): number | false {
  if (
    typeof document !== "undefined" &&
    document.visibilityState === "hidden"
  ) {
    return false;
  }
  return NOTIFICATION_UNREAD_POLL_MS;
}

export function notificationBadgeText(count: number): string | null {
  if (count <= 0) {
    return null;
  }
  return count > 9 ? "9+" : String(count);
}

export function notificationBellLabel(count: number): string {
  if (count <= 0) {
    return "Notifications";
  }
  return `Notifications, ${count} unread`;
}

/** "2m", "14m", "1h", "1d", then a short date. */
export function formatNotificationTime(
  createdAt: string,
  now = Date.now()
): string {
  const then = new Date(createdAt).getTime();
  if (Number.isNaN(then)) {
    return "";
  }
  const elapsed = Math.max(0, now - then);
  if (elapsed < HOUR_MS) {
    return `${Math.max(1, Math.floor(elapsed / MINUTE_MS))}m`;
  }
  if (elapsed < DAY_MS) {
    return `${Math.floor(elapsed / HOUR_MS)}h`;
  }
  if (elapsed < 7 * DAY_MS) {
    return `${Math.floor(elapsed / DAY_MS)}d`;
  }
  const date = new Date(then);
  const sameYear = date.getFullYear() === new Date(now).getFullYear();
  return (sameYear ? formatAppDateShort(date) : formatAppDate(date)) ?? "";
}

export function splitAppHref(href: string): {
  to: string;
  search?: Record<string, string>;
  hash?: string;
} {
  const hashAt = href.indexOf("#");
  const beforeHash = hashAt === -1 ? href : href.slice(0, hashAt);
  const hash = hashAt === -1 ? "" : href.slice(hashAt + 1);
  const queryAt = beforeHash.indexOf("?");
  const to =
    (queryAt === -1 ? beforeHash : beforeHash.slice(0, queryAt)) || "/";
  const query = queryAt === -1 ? "" : beforeHash.slice(queryAt + 1);
  const search = query
    ? Object.fromEntries(new URLSearchParams(query))
    : undefined;
  return {
    to,
    ...(search ? { search } : {}),
    ...(hash ? { hash } : {}),
  };
}

type TitlePart = { text: string; strong: boolean };

export function notificationTitleParts(
  item: Pick<NotificationItem, "title" | "kind" | "actor">
): TitlePart[] {
  const name = item.actor?.name;
  if (name && item.title.startsWith(name)) {
    const rest = item.title.slice(name.length);
    return rest
      ? [
          { text: name, strong: true },
          { text: rest, strong: false },
        ]
      : [{ text: name, strong: true }];
  }
  if (item.kind === "syncFailures") {
    return [{ text: item.title, strong: true }];
  }
  if (item.kind === "importFinished") {
    for (const source of ["Letterboxd", "Goodreads", "StoryGraph"]) {
      const index = item.title.indexOf(source);
      if (index === -1) {
        continue;
      }
      const before = item.title.slice(0, index);
      const after = item.title.slice(index + source.length);
      return [
        ...(before ? [{ text: before, strong: false }] : []),
        { text: source, strong: true },
        ...(after ? [{ text: after, strong: false }] : []),
      ];
    }
  }
  return [{ text: item.title, strong: false }];
}

function asRecord(value: unknown): Record<string, unknown> | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return null;
  }
  return value as Record<string, unknown>;
}

function messageFrom(body: unknown): string | null {
  const record = asRecord(body);
  if (!record) {
    return null;
  }
  if (typeof record.error === "string" && record.error.length > 0) {
    return record.error;
  }
  if (typeof record.message === "string" && record.message.length > 0) {
    return record.message;
  }
  return null;
}

async function readError(
  response: Response,
  fallback: string
): Promise<string> {
  try {
    return messageFrom(await response.json()) ?? fallback;
  } catch {
    return fallback;
  }
}

function presentationFor(item: NotificationItem): {
  icon: LucideIcon;
  tone: Tone;
} {
  const base = KIND_PRESENTATION[item.kind];
  if (
    item.kind === "importFinished" &&
    item.title.toLowerCase().includes("failed")
  ) {
    return { icon: CircleAlert, tone: "error" };
  }
  return base;
}

function markItemRead(
  current: ListCache | undefined,
  id: string,
  readAt: string
): ListCache | undefined {
  if (!current) {
    return current;
  }
  const wasUnread = current.pages.some((page) =>
    page.items.some((item) => item.id === id && item.readAt == null)
  );
  return {
    ...current,
    pages: current.pages.map((page) => ({
      ...page,
      unreadCount: wasUnread
        ? Math.max(0, page.unreadCount - 1)
        : page.unreadCount,
      items: page.items.map((item) =>
        item.id === id && item.readAt == null ? { ...item, readAt } : item
      ),
    })),
  };
}

function markEveryRead(
  current: ListCache | undefined,
  readAt: string
): ListCache | undefined {
  if (!current) {
    return current;
  }
  return {
    ...current,
    pages: current.pages.map((page) => ({
      ...page,
      unreadCount: 0,
      items: page.items.map((item) =>
        item.readAt == null ? { ...item, readAt } : item
      ),
    })),
  };
}

async function fetchNotificationPage(
  cursor: string | null
): Promise<NotificationListResponse> {
  const params = new URLSearchParams({ limit: String(PAGE_SIZE) });
  if (cursor) {
    params.set("cursor", cursor);
  }
  const response = await fetch(`/api/notifications?${params}`);
  if (!response.ok) {
    throw new Error(await readError(response, "Couldn't load notifications"));
  }
  return (await response.json()) as NotificationListResponse;
}

function AppLink({
  href,
  className,
  children,
  onClick,
}: {
  href: string;
  className?: string;
  children: ReactNode;
  onClick?: (event: MouseEvent<HTMLAnchorElement>) => void;
}) {
  const destination = splitAppHref(href);
  return (
    <Link
      className={className}
      hash={destination.hash}
      onClick={onClick}
      search={destination.search as never}
      to={destination.to as never}
    >
      {children}
    </Link>
  );
}

export function NotificationBell({
  signedIn = true,
  previewItems,
}: {
  signedIn?: boolean;
  /**
   * Dev preview rows. Skips the inbox request and opens the panel.
   * The dashboard never passes this.
   */
  previewItems?: NotificationItem[];
}) {
  const preview = previewItems != null;
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const rootRef = useRef<HTMLDivElement>(null);
  const panelRef = useRef<HTMLElement>(null);
  const bellRef = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(preview);
  const [pending, setPending] = useState<{
    id: string;
    action: PendingAction;
  } | null>(null);
  const [layout, setLayout] = useState<PanelLayout>({ shift: 0, width: 412 });

  const unreadQuery = useQuery({
    queryKey: UNREAD_KEY,
    enabled: signedIn && !preview,
    refetchOnWindowFocus: true,
    refetchInterval: notificationUnreadRefetchInterval,
    refetchIntervalInBackground: false,
    queryFn: async (): Promise<UnreadCountResponse> => {
      const response = await fetch("/api/notifications/unread-count");
      if (!response.ok) {
        throw new Error(
          await readError(response, "Couldn't load unread notifications")
        );
      }
      return (await response.json()) as UnreadCountResponse;
    },
  });

  const listQuery = useInfiniteQuery({
    queryKey: LIST_KEY,
    enabled: signedIn && open && !preview,
    initialPageParam: null as string | null,
    staleTime: 0,
    refetchOnWindowFocus: false,
    queryFn: async ({ pageParam }) => {
      const page = await fetchNotificationPage(pageParam);
      queryClient.setQueryData(UNREAD_KEY, {
        unreadCount: page.unreadCount,
      });
      return page;
    },
    getNextPageParam: (last) => last.nextCursor,
  });

  useLayoutEffect(() => {
    if (!open) {
      return;
    }
    const measure = () => {
      const node = rootRef.current;
      const parent = node?.parentElement;
      if (!node || !parent) {
        return;
      }
      const parentRight = parent.getBoundingClientRect().right;
      const nodeRight = node.getBoundingClientRect().right;
      if (parentRight === 0 && nodeRight === 0) {
        setLayout({ shift: 0, width: 412 });
        return;
      }
      const rightInset = window.innerWidth - parentRight;
      const side = 16;
      const available = Math.max(
        0,
        window.innerWidth - side - Math.max(side, rightInset)
      );
      setLayout({
        shift: parentRight - nodeRight,
        width: Math.min(412, available),
      });
    };
    measure();
    window.addEventListener("resize", measure);
    return () => window.removeEventListener("resize", measure);
  }, [open]);

  useEffect(() => {
    if (!open) {
      return;
    }
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target;
      if (!(target instanceof Node)) {
        return;
      }
      if (
        panelRef.current?.contains(target) ||
        bellRef.current?.contains(target)
      ) {
        return;
      }
      setOpen(false);
    };
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.key !== "Escape") {
        return;
      }
      event.preventDefault();
      setOpen(false);
      bellRef.current?.focus();
    };
    const onFocusIn = (event: FocusEvent) => {
      const target = event.target;
      if (
        target instanceof Node &&
        target !== document.body &&
        !panelRef.current?.contains(target) &&
        !bellRef.current?.contains(target)
      ) {
        setOpen(false);
      }
    };
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    document.addEventListener("focusin", onFocusIn);
    return () => {
      document.removeEventListener("focusin", onFocusIn);
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  // The panel is right after the bell, but say that it opened: a screen reader
  // reads its name when focus lands on it. The dev preview starts open.
  useEffect(() => {
    if (open && !preview) {
      panelRef.current?.focus({ preventScroll: true });
    }
  }, [open, preview]);

  const markAll = useMutation({
    mutationFn: async () => {
      const response = await fetch("/api/notifications/read", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ all: true }),
      });
      if (!response.ok) {
        throw new Error(
          await readError(response, "Couldn't mark notifications read")
        );
      }
      return (await response.json()) as UnreadCountResponse;
    },
    onMutate: async () => {
      await queryClient.cancelQueries({ queryKey: ["notifications"] });
      const previousList = queryClient.getQueryData<ListCache>(LIST_KEY);
      const previousUnread =
        queryClient.getQueryData<UnreadCountResponse>(UNREAD_KEY);
      const readAt = new Date().toISOString();
      queryClient.setQueryData<ListCache>(LIST_KEY, (current) =>
        markEveryRead(current, readAt)
      );
      queryClient.setQueryData<UnreadCountResponse>(UNREAD_KEY, {
        unreadCount: 0,
      });
      return { previousList, previousUnread };
    },
    onError: (error, _variables, context) => {
      if (context) {
        queryClient.setQueryData(LIST_KEY, context.previousList);
        queryClient.setQueryData(UNREAD_KEY, context.previousUnread);
      }
      toast.error(
        error instanceof Error && error.message
          ? error.message
          : "Couldn't mark notifications read"
      );
    },
    onSuccess: (body) => {
      queryClient.setQueryData(UNREAD_KEY, {
        unreadCount: body.unreadCount,
      });
    },
  });

  if (!signedIn) {
    return null;
  }

  const unreadCount = preview
    ? previewItems.filter((item) => item.readAt == null).length
    : (unreadQuery.data?.unreadCount ?? 0);
  const badge = notificationBadgeText(unreadCount);
  const items = preview
    ? previewItems
    : (listQuery.data?.pages.flatMap((page) => page.items) ?? []);
  const hasUnreadItem = items.some((item) => item.readAt == null);
  const canMarkAll = unreadCount > 0 || hasUnreadItem;

  const openItem = (item: NotificationItem) => {
    if (!item.href) {
      return;
    }
    const destination = splitAppHref(item.href);
    if (item.readAt == null) {
      const previousList = queryClient.getQueryData<ListCache>(LIST_KEY);
      const previousUnread =
        queryClient.getQueryData<UnreadCountResponse>(UNREAD_KEY);
      const readAt = new Date().toISOString();
      queryClient.setQueryData<ListCache>(LIST_KEY, (current) =>
        markItemRead(current, item.id, readAt)
      );
      queryClient.setQueryData<UnreadCountResponse>(UNREAD_KEY, (current) => ({
        unreadCount: Math.max(0, (current?.unreadCount ?? 1) - 1),
      }));
      void Promise.resolve(
        fetch("/api/notifications/read", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ ids: [item.id] }),
        })
      )
        .then(async (response) => {
          if (!response.ok) {
            throw new Error("mark read failed");
          }
          const body = (await response.json()) as UnreadCountResponse;
          queryClient.setQueryData(UNREAD_KEY, {
            unreadCount: body.unreadCount,
          });
        })
        .catch(() => {
          queryClient.setQueryData(LIST_KEY, previousList);
          queryClient.setQueryData(UNREAD_KEY, previousUnread);
        });
    }
    setOpen(false);
    void navigate({
      to: destination.to,
      search: destination.search,
      hash: destination.hash,
    } as never);
  };

  const decideFriendRequest = async (
    item: NotificationItem,
    action: "accept" | "decline"
  ) => {
    if (item.action?.type !== "friendRequest" || !item.action.pending) {
      return;
    }
    const userId = item.action.userId;
    setPending({ id: item.id, action });
    try {
      const response = await fetch(`/api/social/friend-requests/${action}`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ userId }),
      });
      if (!response.ok) {
        throw new Error(
          await readError(response, "Couldn't update that request")
        );
      }
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: LIST_KEY }),
        queryClient.invalidateQueries({ queryKey: UNREAD_KEY }),
        queryClient.invalidateQueries({ queryKey: ["social"] }),
        queryClient.invalidateQueries({ queryKey: ["profile"] }),
      ]);
    } catch (error) {
      toast.error(
        error instanceof Error && error.message
          ? error.message
          : "Couldn't update that request"
      );
    } finally {
      setPending((current) => (current?.id === item.id ? null : current));
    }
  };

  const retrySync = async (item: NotificationItem) => {
    if (item.action?.type !== "retrySync") {
      return;
    }
    setPending({ id: item.id, action: "retry" });
    try {
      const { finished, description } = await startSync(item.action.provider);
      toast.success(finished ? "Sync completed" : "Sync started", {
        description,
      });
      const readResponse = await fetch("/api/notifications/read", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ ids: [item.id] }),
      });
      if (!readResponse.ok) {
        throw new Error(
          await readError(readResponse, "Couldn't mark that notification read")
        );
      }
      const readBody = (await readResponse.json()) as UnreadCountResponse;
      const readAt = new Date().toISOString();
      queryClient.setQueryData(UNREAD_KEY, {
        unreadCount: readBody.unreadCount,
      });
      queryClient.setQueryData<ListCache>(LIST_KEY, (current) =>
        markItemRead(current, item.id, readAt)
      );
    } catch (error) {
      toast.error(
        error instanceof Error && error.message ? error.message : "Sync failed"
      );
    } finally {
      setPending((current) => (current?.id === item.id ? null : current));
    }
  };

  const onRowClick = (
    event: MouseEvent<HTMLLIElement>,
    item: NotificationItem
  ) => {
    const target = event.target;
    if (target instanceof Element && target.closest("button, a")) {
      return;
    }
    void openItem(item);
  };

  const onRowKeyDown = (
    event: KeyboardEvent<HTMLLIElement>,
    item: NotificationItem
  ) => {
    if (event.target !== event.currentTarget) {
      return;
    }
    if (event.key !== "Enter" && event.key !== " ") {
      return;
    }
    event.preventDefault();
    void openItem(item);
  };

  return (
    <div className="relative shrink-0" ref={rootRef}>
      <button
        aria-controls="notifications-panel"
        aria-expanded={open}
        aria-label={notificationBellLabel(unreadCount)}
        data-app-chrome="icon"
        className={cn(
          "relative grid size-[34px] place-items-center rounded-full border",
          "border-border bg-[var(--field)] text-foreground",
          "transition-[border-color,background-color,color] duration-150",
          "hover:border-foreground/25 hover:text-foreground",
          open && "border-primary bg-card text-foreground",
          focusRing
        )}
        onClick={() => setOpen((current) => !current)}
        ref={bellRef}
        type="button"
      >
        <Bell aria-hidden className="size-4" strokeWidth={1.75} />
        {badge ? (
          <span
            aria-hidden
            className="absolute -top-1 -right-1 inline-flex h-[17px] min-w-[17px] items-center justify-center rounded-full border-2 border-background bg-primary px-[5px] font-semibold text-[10.5px] text-primary-foreground"
          >
            {badge}
          </span>
        ) : null}
      </button>
      {open ? (
        <section
          aria-label="Notifications"
          className="notification-panel absolute top-[calc(100%+12px)] z-[60] overflow-hidden outline-none rounded-[14px] border border-border bg-card text-foreground shadow-[0_22px_56px_var(--glass-shadow),0_0_0_1px_var(--glass-edge)]"
          id="notifications-panel"
          ref={panelRef}
          style={{ right: -layout.shift, width: layout.width }}
          tabIndex={-1}
        >
          <div className="flex items-center justify-between border-border border-b px-4 py-[14px]">
            <h2 className="font-semibold text-[15px] text-foreground leading-5 tracking-[-0.12px]">
              Notifications
            </h2>
            <button
              className={cn(
                "rounded-[6px] px-1.5 py-1 font-medium text-[12.5px] text-primary transition-colors",
                "hover:bg-primary/10 disabled:cursor-default disabled:bg-transparent disabled:text-muted-foreground",
                focusRing
              )}
              disabled={!canMarkAll || markAll.isPending}
              onClick={() => markAll.mutate()}
              type="button"
            >
              Mark all read
            </button>
          </div>
          <PanelBody
            canLoadMore={Boolean(listQuery.hasNextPage)}
            decideFriendRequest={decideFriendRequest}
            error={listQuery.isError}
            items={items}
            loading={listQuery.isLoading}
            loadingMore={listQuery.isFetchingNextPage}
            onLoadMore={() => void listQuery.fetchNextPage()}
            onRetry={() => void listQuery.refetch()}
            onRowClick={onRowClick}
            onRowKeyDown={onRowKeyDown}
            pending={pending}
            retrySync={retrySync}
          />
        </section>
      ) : null}
    </div>
  );
}

function PanelBody({
  items,
  loading,
  error,
  canLoadMore,
  loadingMore,
  pending,
  onRetry,
  onLoadMore,
  onRowClick,
  onRowKeyDown,
  decideFriendRequest,
  retrySync,
}: {
  items: NotificationItem[];
  loading: boolean;
  error: boolean;
  canLoadMore: boolean;
  loadingMore: boolean;
  pending: { id: string; action: PendingAction } | null;
  onRetry: () => void;
  onLoadMore: () => void;
  onRowClick: (
    event: MouseEvent<HTMLLIElement>,
    item: NotificationItem
  ) => void;
  onRowKeyDown: (
    event: KeyboardEvent<HTMLLIElement>,
    item: NotificationItem
  ) => void;
  decideFriendRequest: (
    item: NotificationItem,
    action: "accept" | "decline"
  ) => void;
  retrySync: (item: NotificationItem) => void;
}) {
  if (loading) {
    return (
      <p className="px-4 py-6 text-[13.5px] text-muted-foreground leading-[19px]">
        Loading…
      </p>
    );
  }
  if (error) {
    return (
      <div className="flex flex-col items-start gap-2 px-4 py-6">
        <p className="text-[13.5px] text-muted-foreground leading-[19px]">
          Couldn't load notifications
        </p>
        <button
          className={cn(secondaryButtonClass, focusRing)}
          onClick={onRetry}
          type="button"
        >
          Retry
        </button>
      </div>
    );
  }
  if (items.length === 0) {
    return (
      <p className="px-4 py-6 text-[13.5px] text-muted-foreground leading-[19px]">
        You're all caught up
      </p>
    );
  }
  return (
    <ul className="max-h-[min(520px,calc(100dvh-8rem))] overflow-y-auto">
      {items.map((item) => (
        <NotificationRow
          busy={pending?.id === item.id}
          item={item}
          key={item.id}
          onClick={onRowClick}
          onDecide={decideFriendRequest}
          onKeyDown={onRowKeyDown}
          onRetry={retrySync}
          pendingAction={pending?.id === item.id ? pending.action : null}
        />
      ))}
      {canLoadMore ? (
        <li className="px-4 py-3">
          <button
            className={cn(secondaryButtonClass, focusRing)}
            disabled={loadingMore}
            onClick={onLoadMore}
            type="button"
          >
            {loadingMore ? "Loading…" : "Load more"}
          </button>
        </li>
      ) : null}
    </ul>
  );
}

const secondaryButtonClass =
  "rounded-[7px] border border-border bg-card px-[11px] py-[5px] font-medium text-[12px] text-foreground transition-colors hover:border-foreground/20 hover:bg-accent disabled:cursor-default disabled:opacity-65";

const primaryButtonClass =
  "rounded-[7px] border border-primary bg-primary px-[11px] py-[5px] font-medium text-[12px] text-primary-foreground transition-colors hover:bg-primary/90 disabled:cursor-default disabled:opacity-65";

function NotificationRow({
  item,
  busy,
  pendingAction,
  onClick,
  onKeyDown,
  onDecide,
  onRetry,
}: {
  item: NotificationItem;
  busy: boolean;
  pendingAction: PendingAction | null;
  onClick: (event: MouseEvent<HTMLLIElement>, item: NotificationItem) => void;
  onKeyDown: (
    event: KeyboardEvent<HTMLLIElement>,
    item: NotificationItem
  ) => void;
  onDecide: (item: NotificationItem, action: "accept" | "decline") => void;
  onRetry: (item: NotificationItem) => void;
}) {
  const unread = item.readAt == null;
  const { icon: Icon, tone } = presentationFor(item);
  const stop = (event: MouseEvent) => {
    event.stopPropagation();
  };
  return (
    <li
      className={cn(
        "flex cursor-pointer items-start gap-3 border-border border-b px-4 py-[13px] last:border-b-0",
        unread && "bg-[color-mix(in_oklch,var(--primary)_5.5%,var(--card))]",
        "hover:bg-muted",
        focusRing
      )}
      onClick={(event) => onClick(event, item)}
      onKeyDown={(event) => onKeyDown(event, item)}
      tabIndex={0}
    >
      <div
        aria-hidden
        className={cn(
          "mt-px grid size-[34px] shrink-0 place-items-center rounded-[9px] border",
          TONE_CLASS[tone]
        )}
      >
        <Icon className="size-4" strokeWidth={1.75} />
      </div>
      <div className="min-w-0 flex-1">
        <p className="text-[13.5px] text-foreground leading-[19px]">
          {notificationTitleParts(item).map((part, index) =>
            part.strong ? (
              <strong
                className="font-semibold text-foreground"
                key={`${index}-strong`}
              >
                {part.text}
              </strong>
            ) : (
              <span key={`${index}-plain`}>{part.text}</span>
            )
          )}
        </p>
        {item.body ? (
          <p className="mt-1 border-border border-l-2 pl-2 text-[12.5px] text-muted-foreground leading-[17px]">
            {item.kind === "checkInReady" ||
            item.kind === "moderation" ||
            item.kind === "reconnectNeeded"
              ? item.body.replaceAll(" kcal", "\u00a0kcal")
              : `“${item.body}”`}
          </p>
        ) : null}
        <RowActions
          busy={busy}
          item={item}
          onDecide={onDecide}
          onRetry={onRetry}
          pendingAction={pendingAction}
          stop={stop}
        />
      </div>
      <div className="mt-0.5 flex shrink-0 flex-col items-end gap-[7px]">
        <time
          className="whitespace-nowrap text-[11.5px] text-muted-foreground leading-[15px]"
          dateTime={item.createdAt}
        >
          {formatNotificationTime(item.createdAt)}
        </time>
        {unread ? (
          <span
            aria-label="Unread"
            className="size-[7px] rounded-full bg-primary shadow-[0_0_0_3px_color-mix(in_srgb,var(--primary)_18%,transparent)]"
            role="img"
          />
        ) : null}
      </div>
    </li>
  );
}

function RowActions({
  item,
  busy,
  pendingAction,
  stop,
  onDecide,
  onRetry,
}: {
  item: NotificationItem;
  busy: boolean;
  pendingAction: PendingAction | null;
  stop: (event: MouseEvent) => void;
  onDecide: (item: NotificationItem, action: "accept" | "decline") => void;
  onRetry: (item: NotificationItem) => void;
}) {
  const action = item.action;
  if (!action) {
    return null;
  }
  if (action.type === "friendRequest") {
    if (!action.pending) {
      return null;
    }
    return (
      <div className="mt-2 flex items-center gap-2">
        <button
          className={cn(primaryButtonClass, focusRing)}
          disabled={busy}
          onClick={(event) => {
            stop(event);
            onDecide(item, "accept");
          }}
          type="button"
        >
          Accept
        </button>
        <button
          className={cn(secondaryButtonClass, focusRing)}
          disabled={busy}
          onClick={(event) => {
            stop(event);
            onDecide(item, "decline");
          }}
          type="button"
        >
          Decline
        </button>
      </div>
    );
  }
  if (action.type === "retrySync") {
    return (
      <div className="mt-2 flex items-center gap-2">
        <button
          aria-busy={pendingAction === "retry"}
          className={cn(secondaryButtonClass, focusRing)}
          disabled={busy}
          onClick={(event) => {
            stop(event);
            void onRetry(item);
          }}
          type="button"
        >
          {pendingAction === "retry" ? "Retrying…" : "Retry sync"}
        </button>
      </div>
    );
  }
  return (
    <div className="mt-2 flex items-center gap-2">
      <AppLink
        className={cn(secondaryButtonClass, focusRing, "no-underline")}
        href={action.href}
        onClick={stop}
      >
        Reconnect
      </AppLink>
    </div>
  );
}
