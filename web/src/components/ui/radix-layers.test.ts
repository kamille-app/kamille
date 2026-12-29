// @vitest-environment node
import { existsSync, readdirSync, readFileSync, realpathSync } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

// Radix keeps the stack of open layers (dialogs, popovers, menus, selects)
// and the stack of focus traps in module state. Each copy of these packages
// has its own stack. When `@radix-ui/react-dialog` uses one copy and
// popover, select, dropdown-menu or tooltip use another, a popover opened
// inside a dialog gets no focus or clicks, and Escape closes the dialog too.
// That happened when one Radix package was bumped on its own (#402).
const SHARED = [
  "@radix-ui/react-dismissable-layer",
  "@radix-ui/react-focus-scope",
  "@radix-ui/react-portal",
];

/** Every installed copy of `name`, as version -> paths, under node_modules. */
function installedCopies(name: string) {
  const copies = new Map<string, string[]>();
  const seen = new Set<string>();
  const visit = (modules: string) => {
    if (!existsSync(modules)) return;
    const real = realpathSync(modules);
    if (seen.has(real)) return;
    seen.add(real);
    for (const entry of readdirSync(modules)) {
      const dirs = entry.startsWith("@")
        ? readdirSync(path.join(modules, entry)).map((child) =>
            path.join(modules, entry, child)
          )
        : [path.join(modules, entry)];
      for (const dir of dirs) {
        const pkgJson = path.join(dir, "package.json");
        if (
          dir.endsWith(path.join(...name.split("/"))) &&
          existsSync(pkgJson)
        ) {
          const pkg = JSON.parse(readFileSync(pkgJson, "utf8")) as {
            name?: string;
            version?: string;
          };
          if (pkg.name === name && pkg.version) {
            const where = path.relative(process.cwd(), dir);
            copies.set(pkg.version, [
              ...(copies.get(pkg.version) ?? []),
              where,
            ]);
          }
        }
        // Nested copies (and Bun's isolated `.bun/<pkg>/node_modules`).
        visit(path.join(dir, "node_modules"));
      }
    }
  };
  visit(path.resolve("node_modules"));
  return copies;
}

describe("Radix layer packages", () => {
  it.each(SHARED)("installs one version of %s", (name) => {
    const copies = installedCopies(name);
    const versions = [...copies.keys()];
    const found = versions
      .map((version) => `  ${version}: ${copies.get(version)?.join(", ")}`)
      .join("\n");
    expect(
      versions,
      [
        `${name} is installed in ${versions.length} versions:`,
        found,
        "Radix tracks open dialogs, popovers, menus and focus traps through this package, separately in each copy.",
        "With two copies, a popover, select or menu inside a dialog gets no focus or clicks, and Escape closes the dialog too.",
        "This happens when one @radix-ui/* package is upgraded without the others.",
        "Upgrade the @radix-ui/* packages together (or undo the lone upgrade), run `bun install`, and check that bun.lock lists one version.",
      ].join("\n")
    ).toHaveLength(1);
  });
});
