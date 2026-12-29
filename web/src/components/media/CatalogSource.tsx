import type { CatalogResults } from "@/lib/media/catalog-search";

/** Keep the broader search reachable even when the local catalogue has hits. */
export function CatalogSource({
  provider,
  source,
  onExpand,
}: {
  provider: "Hardcover" | "TMDB";
  source?: CatalogResults<unknown>["source"];
  onExpand: () => void;
}) {
  if (source !== "local" && source !== "fallback") {
    return null;
  }
  return (
    <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 px-3 py-2 text-xs text-muted-foreground">
      <span role="status">
        {source === "local"
          ? "From Kamille’s catalog"
          : `${provider} unavailable. Showing Kamille’s results.`}
      </span>
      <button
        className="font-medium text-foreground underline underline-offset-2"
        onClick={onExpand}
        type="button"
      >
        {source === "local" ? `Search ${provider}` : `Retry ${provider}`}
      </button>
    </div>
  );
}
