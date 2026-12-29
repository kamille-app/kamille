import { Link, useNavigate } from "@tanstack/react-router";
import {
  ChevronRight,
  ArrowUpRight,
  PanelLeftClose,
  PanelLeftOpen,
  Search,
  X,
} from "lucide-react";
import {
  type ReactNode,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";
import { Button } from "@/components/ui/button";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";
import type {
  SectionGroup,
  SectionPage,
  SectionSearchResult,
} from "./section-index";

type SectionNavCopy = {
  navLabel: string;
  searchLabel: string;
  placeholder: string;
  empty: (query: string) => string;
};

type SectionNavProps = {
  currentPath: string;
  /** "sidebar" for the desktop side menu, "menu" for the phone screen. */
  variant: "sidebar" | "menu";
  groups: SectionGroup[];
  search: (query: string) => SectionSearchResult[];
  pageForPath: (path: string) => SectionPage | undefined;
  copy: SectionNavCopy;
  /** Sidebar only: show just the page icons. */
  collapsed?: boolean;
  /** Sidebar only: when given, the menu shows a button to collapse it. */
  onCollapsedChange?: (collapsed: boolean) => void;
};

function resultHash(result: SectionSearchResult): string | undefined {
  return result.page.external || !result.entry.anchor
    ? undefined
    : result.entry.anchor;
}

export function SectionNav({
  currentPath,
  variant,
  groups,
  search,
  pageForPath,
  copy,
  collapsed = false,
  onCollapsedChange,
}: SectionNavProps) {
  const [query, setQuery] = useState("");
  const searchRef = useRef<HTMLInputElement>(null);
  const focusSearchOnOpen = useRef(false);
  const navigate = useNavigate();
  const searchId = useId();
  const results = useMemo(() => search(query), [query, search]);
  const activePage = pageForPath(currentPath);
  const searching = query.trim().length > 0;
  const isMenu = variant === "menu";
  const canCollapse = !isMenu && onCollapsedChange !== undefined;
  const isCollapsed = canCollapse && collapsed;

  useEffect(() => {
    if (!isCollapsed && focusSearchOnOpen.current) {
      focusSearchOnOpen.current = false;
      searchRef.current?.focus();
    }
  }, [isCollapsed]);

  const openResult = (result: SectionSearchResult) => {
    setQuery("");
    void navigate({ to: result.page.to, hash: resultHash(result) });
  };

  if (isCollapsed) {
    return (
      <CollapsedSectionNav
        activePageId={activePage?.id}
        copy={copy}
        groups={groups}
        onExpand={(focusSearch) => {
          focusSearchOnOpen.current = focusSearch;
          onCollapsedChange?.(false);
        }}
      />
    );
  }

  const searchBox = (
    <div className="relative min-w-0 flex-1">
      <label className="sr-only" htmlFor={searchId}>
        {copy.searchLabel}
      </label>
      <Search className="pointer-events-none absolute top-1/2 left-3 h-4 w-4 -translate-y-1/2 text-muted-foreground" />
      <input
        className="field-control h-10 w-full min-w-0 rounded-full py-1 pr-9 pl-9 text-base outline-none placeholder:text-muted-foreground focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50 md:text-sm"
        id={searchId}
        ref={searchRef}
        onChange={(event) => setQuery(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Enter" && results[0]) {
            event.preventDefault();
            openResult(results[0]);
          }
          if (event.key === "Escape") {
            setQuery("");
          }
        }}
        placeholder={copy.placeholder}
        type="search"
        value={query}
      />
      {searching ? (
        <button
          aria-label="Clear search"
          className="absolute top-1/2 right-2 flex h-7 w-7 -translate-y-1/2 items-center justify-center rounded-full text-muted-foreground hover:bg-accent hover:text-foreground"
          onClick={() => setQuery("")}
          type="button"
        >
          <X className="h-4 w-4" />
        </button>
      ) : null}
    </div>
  );

  return (
    <nav aria-label={copy.navLabel} className="space-y-4">
      {canCollapse ? (
        <div className="flex items-center gap-2">
          {searchBox}
          <Tooltip>
            <TooltipTrigger asChild>
              <Button
                aria-expanded={true}
                aria-label={`Collapse ${copy.navLabel.toLowerCase()} menu`}
                className="text-muted-foreground"
                onClick={() => {
                  setQuery("");
                  onCollapsedChange?.(true);
                }}
                size="icon-lg"
                type="button"
                variant="ghost"
              >
                <PanelLeftClose />
              </Button>
            </TooltipTrigger>
            <TooltipContent side="right">Collapse menu</TooltipContent>
          </Tooltip>
        </div>
      ) : (
        searchBox
      )}

      {searching ? (
        <div aria-live="polite">
          {results.length === 0 ? (
            <p className="px-3 py-2 text-muted-foreground text-sm">
              {copy.empty(query.trim())}
            </p>
          ) : (
            <ul className="space-y-1">
              {results.map((result) => (
                <li key={`${result.page.id}:${result.entry.anchor}`}>
                  <Link
                    className="flex min-h-11 flex-col justify-center rounded-xl px-3 py-2 hover:bg-accent focus-visible:bg-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
                    hash={resultHash(result)}
                    onClick={() => setQuery("")}
                    to={result.page.to}
                  >
                    <span className="font-medium text-sm">
                      {result.entry.label}
                    </span>
                    <span className="text-muted-foreground text-xs">
                      {result.page.label}
                      {result.entry.description
                        ? ` · ${result.entry.description}`
                        : ""}
                    </span>
                  </Link>
                </li>
              ))}
            </ul>
          )}
        </div>
      ) : (
        <div className="space-y-5">
          {groups.map((group) => (
            <div key={group.id}>
              <p className="mb-1 px-3 font-medium text-muted-foreground text-xs uppercase tracking-wide">
                {group.label}
              </p>
              <ul
                className={cn(
                  isMenu
                    ? "divide-y overflow-hidden rounded-2xl border bg-card"
                    : "space-y-0.5"
                )}
              >
                {group.pages.map((page) => {
                  const Icon = page.icon;
                  const active = page.id === activePage?.id;
                  return (
                    <li key={page.id}>
                      <Link
                        aria-current={active ? "page" : undefined}
                        className={cn(
                          "flex min-h-11 items-center gap-3 px-3 text-sm transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset",
                          isMenu
                            ? "py-3 hover:bg-accent focus-visible:bg-accent"
                            : "rounded-xl py-2 hover:bg-accent focus-visible:bg-accent",
                          active && !isMenu && "bg-accent font-medium"
                        )}
                        to={page.to}
                      >
                        <Icon className="h-4 w-4 shrink-0 text-muted-foreground" />
                        <span className="min-w-0 flex-1">
                          <span className="block">{page.label}</span>
                          {isMenu ? (
                            <span className="block text-muted-foreground text-xs">
                              {page.description}
                            </span>
                          ) : null}
                        </span>
                        {page.external ? (
                          <ArrowUpRight
                            aria-hidden="true"
                            className="h-3.5 w-3.5 shrink-0 text-muted-foreground"
                          />
                        ) : isMenu ? (
                          <ChevronRight
                            aria-hidden="true"
                            className="h-4 w-4 shrink-0 text-muted-foreground"
                          />
                        ) : null}
                      </Link>
                    </li>
                  );
                })}
              </ul>
            </div>
          ))}
        </div>
      )}
    </nav>
  );
}

type CollapsedSectionNavProps = {
  activePageId: string | undefined;
  copy: SectionNavCopy;
  groups: SectionGroup[];
  onExpand: (focusSearch: boolean) => void;
};

/**
 * The side menu folded down to icons, like the app's main sidebar: the
 * headings hide, a gap keeps the groups apart, and each icon names its
 * page on hover.
 */
function CollapsedSectionNav({
  activePageId,
  copy,
  groups,
  onExpand,
}: CollapsedSectionNavProps) {
  return (
    <nav
      aria-label={copy.navLabel}
      className="flex flex-col items-center gap-4"
    >
      <div className="flex flex-col items-center gap-1">
        <CollapsedButton
          expanded={false}
          label={`Expand ${copy.navLabel.toLowerCase()} menu`}
          onClick={() => onExpand(false)}
          tooltip="Expand menu"
        >
          <PanelLeftOpen />
        </CollapsedButton>
        <CollapsedButton
          label={copy.searchLabel}
          onClick={() => onExpand(true)}
          tooltip={copy.searchLabel}
        >
          <Search />
        </CollapsedButton>
      </div>

      {groups.map((group) => (
        <ul
          aria-label={group.label}
          className="flex flex-col items-center gap-1"
          key={group.id}
        >
          {group.pages.map((page) => {
            const Icon = page.icon;
            const active = page.id === activePageId;
            return (
              <li key={page.id}>
                <Tooltip>
                  <TooltipTrigger asChild>
                    <Link
                      aria-current={active ? "page" : undefined}
                      className={cn(
                        "flex h-10 w-10 items-center justify-center rounded-xl text-muted-foreground transition-colors hover:bg-accent hover:text-foreground focus-visible:bg-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset",
                        active && "bg-accent text-foreground"
                      )}
                      to={page.to}
                    >
                      <Icon aria-hidden="true" className="h-4 w-4" />
                      <span className="sr-only">{page.label}</span>
                    </Link>
                  </TooltipTrigger>
                  <TooltipContent side="right">{page.label}</TooltipContent>
                </Tooltip>
              </li>
            );
          })}
        </ul>
      ))}
    </nav>
  );
}

function CollapsedButton({
  label,
  tooltip,
  expanded,
  onClick,
  children,
}: {
  label: string;
  /** Set on the button that opens the menu, for screen readers. */
  expanded?: boolean;
  tooltip: string;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          aria-expanded={expanded}
          aria-label={label}
          className="text-muted-foreground"
          onClick={onClick}
          size="icon-lg"
          type="button"
          variant="ghost"
        >
          {children}
        </Button>
      </TooltipTrigger>
      <TooltipContent side="right">{tooltip}</TooltipContent>
    </Tooltip>
  );
}
