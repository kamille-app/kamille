/** A phone writes where a photo was taken into it. Nobody else gets that. */
import {
  GetObjectCommand,
  ListObjectsV2Command,
  S3Client,
} from "@aws-sdk/client-s3";
import sharp from "sharp";
import { expect } from "vitest";
import { newAccount, profileOf, sql, visit } from "./browser";
import { flow, flowLeftOut } from "./flow";

/** In the part of the photo that holds its place. */
const MARK = "SMOKE-DATUM";

/** A plain colour, taken at 59°54'N 10°44'E. */
const photo = () =>
  sharp({
    create: { width: 640, height: 640, channels: 3, background: "#3a7" },
  })
    .jpeg()
    .withExif({
      IFD0: { Make: "Smoke" },
      IFD3: {
        GPSLatitudeRef: "N",
        GPSLatitude: "59/1 54/1 50/1",
        GPSLongitudeRef: "E",
        GPSLongitude: "10/1 44/1 0/1",
        GPSMapDatum: MARK,
      },
    })
    .toBuffer();

const holdsPlace = (bytes: Uint8Array) => Buffer.from(bytes).includes(MARK);

function bucket() {
  const settings = JSON.parse(process.env.SMOKE_STORAGE || "null");
  if (!settings) {
    return null;
  }
  const s3 = new S3Client({
    endpoint: settings.S3_ENDPOINT,
    region: settings.S3_REGION,
    forcePathStyle: true,
    credentials: {
      accessKeyId: settings.S3_ACCESS_KEY_ID,
      secretAccessKey: settings.S3_SECRET_ACCESS_KEY,
    },
  });
  const Bucket = settings.S3_BUCKET;
  return {
    keys: async () =>
      (
        (await s3.send(new ListObjectsV2Command({ Bucket }))).Contents ?? []
      ).map((object) => object.Key!),
    read: async (Key: string) =>
      (
        await s3.send(new GetObjectCommand({ Bucket, Key }))
      ).Body!.transformToByteArray(),
  };
}

const storage = bucket();
const NAME = "a profile picture is stored without the place it was taken";

if (storage) {
  flow(NAME, () => uploadPicture(storage));
} else {
  flowLeftOut(NAME, "MinIO is not installed (brew install minio)");
}

async function uploadPicture(storage: NonNullable<ReturnType<typeof bucket>>) {
  const buffer = await photo();
  expect(holdsPlace(buffer)).toBe(true);
  expect((await sharp(buffer).metadata()).exif).toBeDefined();

  const gia = await newAccount("Gia");
  // The address of the storage is not https here, as it is in production,
  // and the page's own rules only allow https.
  const context = await profileOf(gia, { bypassCSP: true });
  const page = await context.newPage();
  await visit(page, "/dashboard/settings/account");
  await page
    .locator("#profile-picture-upload")
    .setInputFiles({ name: "photo.jpg", mimeType: "image/jpeg", buffer });
  await page.getByText("Profile picture uploaded successfully").waitFor();
  // It shows, and what the browser got is clean as well.
  const shown = page.getByRole("img", { name: gia.name }).first();
  await shown.waitFor();
  const address = await shown.getAttribute("src");
  const answer = await context.request.get(address!);
  expect(answer.ok()).toBe(true);
  expect(holdsPlace(await answer.body())).toBe(false);

  const files = await sql`
      SELECT key FROM storage_files
      WHERE user_id = ${gia.id} AND deleted_at IS NULL
        AND status IN ('uploaded', 'verified')`;
  expect(files.length).toBeGreaterThan(0);
  for (const { key } of files) {
    const bytes = await storage.read(key);
    expect(holdsPlace(bytes), `the place is in ${key}`).toBe(false);
    expect((await sharp(bytes).metadata()).exif).toBeUndefined();
  }
  // The photo as it was sent is gone too, or waits to be erased.
  const waiting = new Set(
    (await sql`SELECT keys FROM storage_erasures`).flatMap(({ keys }) => keys)
  );
  for (const key of await storage.keys()) {
    if (key.includes(gia.id) && holdsPlace(await storage.read(key))) {
      expect(waiting.has(key), `${key} stays as it was sent`).toBe(true);
    }
  }
}
