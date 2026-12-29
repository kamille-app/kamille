/**
 * The browser side of photos and imports: a 3 MB file goes to the signed
 * storage link only, every request to Kamille stays small, and a 413 with
 * an empty body reads as "too large", not as a blank failure.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { uploadGoodreadsExport } from "@/components/books/api";
import { uploadLetterboxdExport } from "@/components/watching/import/letterboxd-upload";
import {
  MealPhotoUploadError,
  uploadFoodPicture,
  uploadRecipePhotoFile,
} from "@/components/nutrition/meal-photo-upload";

type Sent = { url: string; method: string; bytes: number; body: unknown };

let sent: Sent[] = [];
let puts: Array<{ url: string; type: string; bytes: number }> = [];
let answer: (url: string) => Response | undefined = () => undefined;

class FakeStoragePut {
  url = "";
  type = "";
  status = 0;
  upload: { onprogress: ((event: ProgressEvent) => void) | null } = {
    onprogress: null,
  };
  onload: (() => void) | null = null;
  onerror: (() => void) | null = null;
  open(_method: string, url: string) {
    this.url = url;
  }
  setRequestHeader(name: string, value: string) {
    if (name === "Content-Type") {
      this.type = value;
    }
  }
  send(file: Blob) {
    puts.push({ url: this.url, type: this.type, bytes: file.size });
    this.status = 200;
    queueMicrotask(() => this.onload?.());
  }
}

function json(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

beforeEach(() => {
  sent = [];
  puts = [];
  answer = () => undefined;
  vi.stubGlobal("XMLHttpRequest", FakeStoragePut);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const body = init?.body;
      const bytes =
        typeof body === "string"
          ? new TextEncoder().encode(body).byteLength
          : body instanceof Blob
            ? body.size
            : 0;
      sent.push({
        url,
        method: init?.method ?? "GET",
        bytes,
        body: typeof body === "string" ? JSON.parse(body) : body,
      });
      const custom = answer(url);
      if (custom) {
        return custom;
      }
      if (url.endsWith("-upload") || url.endsWith("/imports/upload")) {
        return json({
          uploadId: "11111111-1111-4111-8111-111111111111",
          putUrl: "https://storage.test/bucket/key?signed",
        });
      }
      return json({ recipe: { id: "r" }, picture: { kind: "own" } });
    })
  );
});

afterEach(() => {
  vi.unstubAllGlobals();
});

const threeMb = () =>
  new File([new Uint8Array(3 * 1024 * 1024)], "IMG_0001.jpg", {
    type: "image/jpeg",
  });

describe("files over 1 MB never go through Kamille's server", () => {
  it.each([
    [
      "recipe photo",
      () => uploadRecipePhotoFile("recipe-1", threeMb()),
      "/api/recipes/recipe-1/photo-upload",
      "/api/recipes/recipe-1/photo",
    ],
    [
      "food picture",
      () => uploadFoodPicture(threeMb(), "celsius astro vibe"),
      "/api/nutrition/food-pictures/own-upload",
      "/api/nutrition/food-pictures/own",
    ],
    [
      "Goodreads export",
      () =>
        uploadGoodreadsExport(
          new File([new Uint8Array(3 * 1024 * 1024)], "export.csv", {
            type: "application/vnd.ms-excel",
          })
        ),
      "/api/reading/imports/upload",
      "/api/reading/imports",
    ],
    [
      "Letterboxd export",
      () =>
        uploadLetterboxdExport(
          new File([new Uint8Array(3 * 1024 * 1024)], "letterboxd.zip", {
            type: "application/x-zip-compressed",
          })
        ),
      "/api/watching/imports/upload",
      "/api/watching/imports",
    ],
  ])("%s", async (_name, send, startUrl, useUrl) => {
    await send();
    expect(puts).toEqual([
      {
        url: "https://storage.test/bucket/key?signed",
        type: expect.stringMatching(
          /^(image\/jpeg|text\/csv|application\/zip)$/
        ),
        bytes: 3 * 1024 * 1024,
      },
    ]);
    expect(sent.map((call) => call.url)).toEqual([startUrl, useUrl]);
    for (const call of sent) {
      expect(call.bytes).toBeLessThan(1024);
    }
    expect(sent[0]?.body).toMatchObject({ sizeBytes: 3 * 1024 * 1024 });
    expect(sent[1]?.body).toMatchObject({
      uploadId: "11111111-1111-4111-8111-111111111111",
    });
  });

  it("signs a Goodreads export as text/csv whatever the browser calls it", async () => {
    await uploadGoodreadsExport(
      new File(["Book Id,Title\n"], "export.csv", {
        type: "application/vnd.ms-excel",
      })
    );
    expect(puts[0]?.type).toBe("text/csv");
  });
});

describe("a 413 with an empty body", () => {
  it("reads as a photo that is too large", async () => {
    answer = (url) =>
      url.endsWith("/photo-upload")
        ? new Response(null, { status: 413 })
        : undefined;
    await expect(uploadRecipePhotoFile("recipe-1", threeMb())).rejects.toEqual(
      new MealPhotoUploadError(
        "This photo is too large. Choose a smaller photo."
      )
    );
    answer = (url) =>
      url.endsWith("/own") ? new Response(null, { status: 413 }) : undefined;
    await expect(uploadFoodPicture(threeMb(), "key")).rejects.toEqual(
      new MealPhotoUploadError(
        "This photo is too large. Choose a smaller photo."
      )
    );
  });

  it("reads as a file that is too large for the Goodreads import", async () => {
    answer = (url) =>
      url.endsWith("/imports/upload")
        ? new Response(null, { status: 413 })
        : undefined;
    await expect(
      uploadGoodreadsExport(new File(["x"], "export.csv"))
    ).rejects.toMatchObject({
      message:
        "That file is larger than 10 MB. Export your library again, or split it.",
    });
  });

  it("shows the server's own message for other refusals", async () => {
    answer = (url) =>
      url.endsWith("/photo-upload")
        ? json(
            {
              error:
                "Your uploads have reached the 5 GB an account can store. Delete some photos to add more.",
            },
            429
          )
        : undefined;
    await expect(uploadRecipePhotoFile("recipe-1", threeMb())).rejects.toThrow(
      "Your uploads have reached the 5 GB an account can store. Delete some photos to add more."
    );
  });
});
