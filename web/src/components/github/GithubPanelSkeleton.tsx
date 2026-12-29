import { Skeleton } from "@/components/ui/skeleton";

/** Shown while the code and then the data load. In its own file, so the page
 * can show it before it has either. */
export function GithubPanelSkeleton() {
  return (
    <div aria-busy className="flex flex-col gap-4" role="status">
      <span className="sr-only">Loading GitHub activity</span>
      <Skeleton className="h-6 w-56" />
      <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
        {Array.from({ length: 4 }, (_, index) => (
          <Skeleton className="h-20 rounded-2xl" key={index} />
        ))}
      </div>
      <Skeleton className="h-40 rounded-[1.25rem]" />
    </div>
  );
}
