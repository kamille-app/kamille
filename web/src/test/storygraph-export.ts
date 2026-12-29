/** The header of a real export of December 2026. */
export const STORYGRAPH_HEADER =
  "Title,Authors,Contributors,ISBN/UID,Format,Read Status,Date Added,Last Date Read,Dates Read,Read Count,Moods,Pace,Character- or Plot-Driven?,Strong Character Development?,Loveable Characters?,Diverse Characters?,Flawed Characters?,Star Rating,Review,Content Warnings,Content Warning Description,Tags,Owned?";

const cell = (value: string) =>
  /[",\n\r]/.test(value) ? `"${value.replaceAll('"', '""')}"` : value;

export function storygraphCsv(
  rows: readonly Record<string, string>[],
  columns: readonly string[] = STORYGRAPH_HEADER.split(",")
): string {
  return [
    columns.map(cell).join(","),
    ...rows.map((row) =>
      columns.map((name) => cell(row[name] ?? "")).join(",")
    ),
  ].join("\n");
}
