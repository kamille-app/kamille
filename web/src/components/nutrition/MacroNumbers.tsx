const MACROS = [
  ["P", "proteinG", "var(--macro-protein)", "protein"],
  ["C", "carbsG", "var(--macro-carbs)", "carbs"],
  ["F", "fatG", "var(--macro-fat)", "fat"],
] as const;

/** "134 kcal P 23 C 8 F 1", each macro in its own color. */
export function MacroNumbers({
  of,
}: {
  of: {
    caloriesKcal: number;
    proteinG: number;
    carbsG: number;
    fatG: number;
  };
}) {
  return (
    <span className="metric inline-flex max-w-full gap-1.5 whitespace-nowrap text-muted-foreground text-xs">
      <span>{Math.round(of.caloriesKcal).toLocaleString("en-US")} kcal</span>
      {MACROS.map(([letter, key, color, name]) => (
        <span key={key} style={{ color }}>
          <abbr className="no-underline" title={`grams of ${name}`}>
            {letter}
          </abbr>{" "}
          {Math.round(of[key])}
        </span>
      ))}
    </span>
  );
}
