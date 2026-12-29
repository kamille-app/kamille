import { Monitor, Moon, Sun } from "lucide-react";

import { useTheme } from "@/components/theme/theme-provider";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";

export function ThemeSwitcher() {
  const { theme, setTheme } = useTheme();

  return (
    <div className="flex w-full items-center gap-3 px-2 py-1.5 text-sm">
      <span className="text-muted-foreground text-xs">Theme</span>
      <ToggleGroup
        className="ml-auto border border-border p-0.5"
        onValueChange={(value) => {
          if (value) {
            setTheme(value as "light" | "dark" | "system");
          }
        }}
        type="single"
        value={theme}
      >
        <ToggleGroupItem
          aria-label="Light theme"
          className="h-5 w-5 p-0"
          value="light"
        >
          <Sun className="h-3 w-3" />
        </ToggleGroupItem>
        <ToggleGroupItem
          aria-label="Dark theme"
          className="h-5 w-5 p-0"
          value="dark"
        >
          <Moon className="h-3 w-3" />
        </ToggleGroupItem>
        <ToggleGroupItem
          aria-label="System theme"
          className="h-5 w-5 p-0"
          value="system"
        >
          <Monitor className="h-3 w-3" />
        </ToggleGroupItem>
      </ToggleGroup>
    </div>
  );
}
