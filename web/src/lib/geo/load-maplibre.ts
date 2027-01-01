/** The map library, its worker and its styles, on the pages that draw a map. */
export async function loadMapLibre() {
  const lib = await import("maplibre-gl");
  const workerUrl = (
    await import("maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url")
  ).default;
  await import("maplibre-gl/dist/maplibre-gl.css");
  lib.setWorkerUrl(workerUrl);
  return lib;
}
