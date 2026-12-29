import { useProvider } from "@/lib/integrations/availability";
import {
  ChefHat,
  ChevronDown,
  HeartPulse,
  type LucideIcon,
  Ruler,
  Target,
  Utensils,
} from "lucide-react";
import type { ReactNode } from "react";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import {
  HEALTH_TABS,
  parseHealthTab,
  type HealthTab,
} from "@/lib/health/page-search";

export const HEALTH_TAB_NAMES: Record<HealthTab, string> = {
  food: "Food",
  recipes: "Recipes",
  strategy: "Strategy",
  measurements: "Measurements",
  whoop: "Whoop",
};

const ICONS: Record<HealthTab, LucideIcon> = {
  food: Utensils,
  recipes: ChefHat,
  strategy: Target,
  measurements: Ruler,
  whoop: HeartPulse,
};

/**
 * Health's title on a phone. The title is the menu of Health's tabs, in place
 * of the row of tabs that wider screens have, and is the same on each of them.
 */
export function HealthPhoneHeader({
  tab,
  title = HEALTH_TAB_NAMES[tab],
  onTabChange,
  children,
}: {
  tab: HealthTab;
  /** Instead of the tab's name: Food shows its day. */
  title?: string;
  onTabChange: (tab: HealthTab) => void;
  /** Actions at the right of the title. */
  children?: ReactNode;
}) {
  const whoop = useProvider("whoop");
  return (
    <div className="flex min-h-9 items-center justify-between gap-2 sm:hidden">
      <DropdownMenu modal={false}>
        <h1 className="min-w-0 font-bold text-[1.7rem] leading-9 tracking-tight">
          <DropdownMenuTrigger
            aria-label={`${title}, Health pages`}
            className="flex max-w-full items-center gap-1 rounded-lg outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            <span className="truncate">{title}</span>
            <ChevronDown
              aria-hidden
              className="size-5 shrink-0 text-muted-foreground"
              strokeWidth={2.5}
            />
          </DropdownMenuTrigger>
        </h1>
        <DropdownMenuContent align="start" className="min-w-56">
          <DropdownMenuLabel className="text-muted-foreground text-xs">
            Health
          </DropdownMenuLabel>
          <DropdownMenuRadioGroup
            onValueChange={(value) => onTabChange(parseHealthTab(value))}
            value={tab}
          >
            {HEALTH_TABS.filter((value) => value !== "whoop" || whoop).map(
              (value) => {
                const Icon = ICONS[value];
                return (
                  <DropdownMenuRadioItem
                    className="min-h-11 rounded-xl text-base data-[state=checked]:font-semibold data-[state=checked]:text-primary"
                    key={value}
                    value={value}
                  >
                    <Icon />
                    {HEALTH_TAB_NAMES[value]}
                  </DropdownMenuRadioItem>
                );
              }
            )}
          </DropdownMenuRadioGroup>
        </DropdownMenuContent>
      </DropdownMenu>
      {children ? (
        <div className="flex shrink-0 items-center gap-1.5">{children}</div>
      ) : null}
    </div>
  );
}
