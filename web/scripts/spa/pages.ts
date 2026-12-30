import { globSync } from "node:fs";
import { resolve, sep } from "node:path";
import { directPage } from "./edge/handler.ts";

/** Browser pages from the route files, such as /dashboard/fitness/log/$id.
 * The root page is left out because every static host already serves it. */
export function pageRoutes(root = process.cwd()): string[] {
  const pages = new Set<string>();
  for (const found of globSync("**/*.tsx", {
    cwd: resolve(root, "src/routes"),
  })) {
    const file = found.split(sep).join("/");
    if (/^(preview\/|__root\.)|\.test\.tsx$/.test(file)) continue;
    const path = "/" + file.replace(/(^|\/)index\.tsx$|\.tsx$/, "");
    if (path === "/") continue;
    if (
      !/^\/[a-zA-Z0-9/$-]+$/.test(path) ||
      !directPage(path.replace(/\$\w+/, "11111111-1111-4111-8111-111111111111"))
    )
      throw new Error(`Unrecognized browser page: ${path}`);
    pages.add(path);
  }
  return [...pages].sort();
}
