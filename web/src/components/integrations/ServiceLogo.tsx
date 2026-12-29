import { Activity, BookOpen, GitBranch } from "lucide-react";
import { cn } from "@/lib/utils";

export function ServiceLogo({ slug }: { slug: string }) {
  const icon = { "aria-hidden": true, className: "size-8 shrink-0" };
  if (slug === "github") return <GitBranch {...icon} />;
  if (slug === "hardcover") return <BookOpen {...icon} />;
  if (slug === "whoop") return <Activity {...icon} />;
  return (
    <img
      alt=""
      className={cn("size-8 shrink-0", slug === "hevy" && "dark:invert")}
      height={32}
      src={`/assets/${slug}.svg`}
      width={32}
    />
  );
}
