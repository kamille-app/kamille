import { describe, expect, it } from "vitest";
import {
  formatStorageSize,
  storageItemCount,
  storageLevel,
  storagePercent,
} from "@/lib/files/storage-size";
import { UPLOAD_LIMITS } from "@/lib/limits";

const KB = 1024;
const MB = 1024 * KB;
const GB = 1024 * MB;

describe("formatStorageSize", () => {
  it("reads like 990 KB, 11 MB and 1.2 GB", () => {
    expect(formatStorageSize(990 * KB)).toBe("990 KB");
    expect(formatStorageSize(11 * MB)).toBe("11 MB");
    expect(formatStorageSize(1.2 * GB)).toBe("1.2 GB");
    expect(formatStorageSize(2.5 * MB)).toBe("2.5 MB");
    expect(formatStorageSize(10.4 * MB)).toBe("10 MB");
  });

  it("uses the same 1024-based GB as the limit", () => {
    expect(formatStorageSize(UPLOAD_LIMITS.storedBytes)).toBe("5 GB");
    expect(formatStorageSize(1024 * MB)).toBe("1 GB");
    expect(formatStorageSize(1000 * MB)).toBe("1000 MB");
    expect(formatStorageSize(4.6 * GB)).toBe("4.6 GB");
  });

  it("never shows a tiny use as nothing", () => {
    expect(formatStorageSize(1)).toBe("1 KB");
    expect(formatStorageSize(1023)).toBe("1 KB");
    expect(formatStorageSize(1024)).toBe("1 KB");
    expect(formatStorageSize(1536)).toBe("1.5 KB");
  });

  it("moves up a unit instead of reading 1024 of one", () => {
    expect(formatStorageSize(1023.9 * KB)).toBe("1 MB");
    expect(formatStorageSize(1023.6 * MB)).toBe("1 GB");
    expect(formatStorageSize(9.96 * MB)).toBe("10 MB");
    expect(formatStorageSize(2 * 1024 * GB)).toBe("2 TB");
  });

  it("reads zero and nonsense as 0 KB", () => {
    expect(formatStorageSize(0)).toBe("0 KB");
    expect(formatStorageSize(-5)).toBe("0 KB");
    expect(formatStorageSize(Number.NaN)).toBe("0 KB");
    expect(formatStorageSize(Number.POSITIVE_INFINITY)).toBe("0 KB");
  });
});

describe("storage level and percent", () => {
  const limitBytes = 5 * GB;

  it("is empty with no files, even with a limit", () => {
    expect(storageLevel({ usedBytes: 0, limitBytes, totalFiles: 0 })).toBe(
      "empty"
    );
    // Only copies from connected services: something stored, nothing used.
    expect(storageLevel({ usedBytes: 0, limitBytes, totalFiles: 3 })).toBe(
      "ok"
    );
  });

  it("says nearly full from 90% and full at the limit", () => {
    const at = (share: number) =>
      storageLevel({
        usedBytes: Math.round(limitBytes * share),
        limitBytes,
        totalFiles: 1,
      });
    expect(at(0.89)).toBe("ok");
    expect(at(0.9)).toBe("nearly-full");
    expect(at(0.999)).toBe("nearly-full");
    expect(at(1)).toBe("full");
    expect(at(1.2)).toBe("full");
  });

  it("rounds the percent down, shows 1% for a tiny use, and caps at 100", () => {
    expect(storagePercent({ usedBytes: 0, limitBytes })).toBe(0);
    expect(storagePercent({ usedBytes: KB, limitBytes })).toBe(1);
    expect(storagePercent({ usedBytes: 0.92 * limitBytes, limitBytes })).toBe(
      92
    );
    expect(storagePercent({ usedBytes: limitBytes - 1, limitBytes })).toBe(99);
    expect(storagePercent({ usedBytes: 2 * limitBytes, limitBytes })).toBe(100);
  });

  it("names counts with the right word", () => {
    expect(storageItemCount("meal", 1)).toBe("1 photo");
    expect(storageItemCount("meal", 1204)).toBe("1,204 photos");
    expect(storageItemCount("variants", 3)).toBe("3 copies");
    expect(storageItemCount("other", 1)).toBe("1 file");
  });
});
