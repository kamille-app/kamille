import { readdirSync, readFileSync } from "node:fs";
import { join, sep } from "node:path";
import { ZXING_CPP_COMMIT } from "zxing-wasm/reader";

type License = {
  name: string;
  version: string;
  identifier: string;
  text?: string;
};

// 2.3.8 declares MIT but omits the file. Upstream added it in 2.3.9.
// https://github.com/theKashey/react-remove-scroll-bar/blob/40feef13e0eb9df430e0e425c5664de93dc2750b/LICENSE
const scrollBarLicense = `MIT License

Copyright (c) 2025 Anton Korzunov <thekashey@gmail.com>

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.`;

function installedLicense(modules: string, name: string): License {
  const dir = join(modules, name);
  const read = (file: string) => readFileSync(join(dir, file), "utf8");
  const { version, license } = JSON.parse(read("package.json"));
  const text = readdirSync(dir)
    .filter((file) => /^(licen[cs]e|copying|notice)(\.|$)/i.test(file))
    .sort()
    .map(read)
    .join("\n\n");
  // This package publishes its MIT terms only in the README.
  if (name === "murmurhash-js" && !text) {
    return {
      name,
      version,
      identifier: license,
      text: read("README.md").split("## License (MIT)")[1],
    };
  }
  return { name, version, identifier: license, text };
}

function notice({ name, version, identifier, text }: License) {
  const id = `${name}@${version}`;
  if (id === "react-remove-scroll-bar@2.3.8" && identifier === "MIT")
    text ||= scrollBarLicense;
  if (!name || !version || !identifier || !text?.trim())
    throw new Error(`Incomplete browser dependency notice for ${id}`);
  return `## ${id} (${identifier})\n\n${text.trim()}`;
}

export function dependencyNotices(
  root: string,
  inventory: string,
  css: string
) {
  const entries: License[] = JSON.parse(inventory);
  if (!entries.length) throw new Error("Empty browser dependency inventory");
  const modules = join(root, "node_modules");
  // Tailwind processes these imports before Vite records the client modules.
  for (const [, name] of css.matchAll(
    /^@import\s+["']((?:@[\w-]+\/)?[\w-]+)["']/gm
  ))
    entries.push(installedLicense(modules, name));

  const sections = ["# Kamille browser dependencies", ...entries.map(notice)];
  if (entries.some((entry) => entry.name === "zxing-wasm")) {
    sections.push(
      "## ZXing-C++ and its WebAssembly reader interface (Apache-2.0)\n\n" +
        `https://github.com/zxing-cpp/zxing-cpp/tree/${ZXING_CPP_COMMIT}\n` +
        "https://www.apache.org/licenses/LICENSE-2.0"
    );
  }

  // MapLibre ships prebundled JS. Its source maps identify embedded modules,
  // but don't record their exact build-time versions. Never print source paths.
  if (entries.some((entry) => entry.name === "maplibre-gl")) {
    const names = new Set<string>();
    for (const file of ["maplibre-gl", "maplibre-gl-worker"]) {
      const map = join(modules, "maplibre-gl/dist", file + ".mjs.map");
      const { sources }: { sources: string[] } = JSON.parse(
        readFileSync(map, "utf8")
      );
      for (const source of sources) {
        const name = source.match(
          /node_modules\/((?:@[\w-]+\/)?[\w-]+)\//
        )?.[1];
        if (name) names.add(name);
      }
    }
    sections.push(
      "# Libraries embedded in MapLibre and its worker\n\n" +
        "Versions below identify the installed copies used for notices. " +
        "MapLibre's source maps identify libraries by name only."
    );
    for (const name of [...names].sort())
      sections.push(notice(installedLicense(modules, name)));
  }
  const result = sections.join("\n\n") + "\n";
  if (
    result.includes(root + sep) ||
    /file:\/\/|\.spa-build-|\/node_modules\//.test(result)
  )
    throw new Error("Local path in browser dependency notices");
  return result;
}
