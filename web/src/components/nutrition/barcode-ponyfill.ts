import { BarcodeDetector, prepareZXingModule } from "barcode-detector/ponyfill";
import zxingReaderWasmUrl from "zxing-wasm/reader/zxing_reader.wasm?url";

/**
 * Browsers without a native BarcodeDetector (Safari, Firefox, most desktop
 * Chrome) use this ponyfill. By default it fetches its WebAssembly from the
 * jsDelivr CDN. Serve the build's own copy instead, so the scanner does not
 * depend on a third-party host or on a CSP that allows one.
 *
 * `zxing-wasm` is pinned to the version `barcode-detector` depends on: the
 * JavaScript glue and the .wasm file must come from the same release.
 */
prepareZXingModule({
  overrides: {
    locateFile: (path: string, prefix: string) =>
      path.endsWith(".wasm") ? zxingReaderWasmUrl : prefix + path,
  },
});

export { BarcodeDetector };
