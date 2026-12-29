import {
  GOODREADS_REQUIRED_COLUMNS,
  GoodreadsCsvError,
  NOT_AN_EXPORT,
  type ParsedGoodreadsRow,
  parseGoodreadsTable,
  readExportTable,
} from "@/lib/reading/goodreads-csv";
import type { BookImportSource } from "@/lib/reading/import-source";
import {
  isStorygraphTable,
  parseStorygraphTable,
} from "@/lib/reading/storygraph-csv";

/**
 * Tells by the header row which of the two exports a file is, and reads it. For
 * one that lacks a column, the parser of the service it is from says which.
 */
export function parseLibraryCsv(
  text: string,
  options: { byteLength?: number } = {}
): { source: BookImportSource; rows: ParsedGoodreadsRow[] } {
  const table = readExportTable(text, options);
  const has = (...names: string[]) =>
    names.every((name) => table.columns.has(name));
  const isStorygraph = isStorygraphTable(table);
  if (has(...GOODREADS_REQUIRED_COLUMNS) || (has("Book Id") && !isStorygraph)) {
    return { source: "goodreads", rows: parseGoodreadsTable(table) };
  }
  if (isStorygraph || has("ISBN/UID", "Read Status")) {
    return { source: "storygraph", rows: parseStorygraphTable(table) };
  }
  throw new GoodreadsCsvError(NOT_AN_EXPORT);
}
