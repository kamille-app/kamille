// Only public, unversioned files can be added here. Never allow a manifest
// to take over a backend path or to return executable code as a document.
const types: Record<string, string[]> = {
  ico: ["image/x-icon", "image/vnd.microsoft.icon"],
  json: ["application/json", "application/manifest+json"],
  png: ["image/png"],
  svg: ["image/svg+xml"],
  txt: ["text/plain"],
  webp: ["image/webp"],
  woff2: ["font/woff2"],
};

export function publicTypes(path: string) {
  if (!/^\/(?:(?:assets|icons|landing)\/)?[\w-]+\.[a-z0-9]+$/.test(path))
    return undefined;
  if (/\/(?:todos\.json|count\.txt)$/i.test(path)) return undefined;
  const extension = path.slice(path.lastIndexOf(".") + 1);
  return Object.hasOwn(types, extension) ? types[extension] : undefined;
}
