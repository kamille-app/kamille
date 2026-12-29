import { Skeleton } from "@/components/ui/skeleton";

/** Shown while the code and then the data load. In its own file, so the page
 * can show it before it has either. */
export function KarmaSkeleton() {
  return (
    <div aria-busy className="flex flex-col gap-4" role="status">
      <span className="sr-only">Loading karma</span>
      <div className="grid gap-4 lg:grid-cols-2">
        <Skeleton className="h-44 rounded-[1.25rem]" />
        <div className="grid grid-cols-2 gap-3">
          {Array.from({ length: 4 }, (_, index) => (
            <Skeleton className="h-20 rounded-2xl" key={index} />
          ))}
        </div>
      </div>
      <Skeleton className="h-56 rounded-[1.25rem]" />
    </div>
  );
}
