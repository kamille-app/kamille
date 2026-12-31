/** bun --no-env-file api/generate-about.ts */
import { writeFileSync } from "node:fs";
import { aboutForOrigin } from "../web/src/lib/api-v1/about";

writeFileSync(
  new URL("./server/src/about.json", import.meta.url),
  JSON.stringify(aboutForOrigin(""), null, 2) + "\n"
);
