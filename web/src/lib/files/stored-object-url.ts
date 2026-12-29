/**
 * Object keys written by `buildObjectKey`. Matching this pattern recognises a
 * stored object after `S3_ENDPOINT` changes, because the host is not part of it.
 */
const STORED_KEY =
  /users\/[^/]+\/(?:profile|general|integration|progress)\/\d{4}\/\d{2}\/\d{2}\/[^/?#]+/;

const VIEW_FILE =
  /^\/api\/files\/([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})\/view(?:[?#]|$)/i;

export type StorageEnv = {
  S3_PUBLIC_BASE_URL?: string;
  S3_ENDPOINT?: string;
  S3_BUCKET?: string;
};

function storageEnv(env?: StorageEnv): StorageEnv {
  if (env) {
    return env;
  }
  return {
    S3_PUBLIC_BASE_URL: process.env.S3_PUBLIC_BASE_URL,
    S3_ENDPOINT: process.env.S3_ENDPOINT,
    S3_BUCKET: process.env.S3_BUCKET,
  };
}

export function storedFileViewPath(fileId: string): string {
  return `/api/files/${fileId}/view`;
}

export function fileIdFromViewPath(url: string): string | null {
  const match = url.match(VIEW_FILE);
  return match?.[1] ?? null;
}

export function storedObjectKey(url: string): string | null {
  const path = url.startsWith("/")
    ? url
    : (() => {
        try {
          return new URL(url).pathname;
        } catch {
          return "";
        }
      })();
  const match = path.match(STORED_KEY);
  return match ? match[0] : null;
}

function bucketPrefixes(env: StorageEnv): string[] {
  const endpoint = env.S3_ENDPOINT?.replace(/\/$/, "");
  const bucket = env.S3_BUCKET;
  if (!endpoint || !bucket) {
    return [];
  }
  const host = endpoint.replace(/^https?:\/\//, "");
  return [
    `${endpoint}/${bucket}/`,
    `https://${host}/${bucket}/`,
    `http://${host}/${bucket}/`,
  ];
}

/** True when the URL addresses this bucket, whatever scheme the endpoint uses. */
export function isBucketObjectUrl(url: string, env?: StorageEnv): boolean {
  return bucketPrefixes(storageEnv(env)).some((prefix) =>
    url.startsWith(prefix)
  );
}

/**
 * A picture we already copied into storage. Relative view paths count, and so
 * does any URL whose path is one of our object keys, even if the host has
 * since been retired.
 */
export function isManagedAvatarUrl(url: string, env?: StorageEnv): boolean {
  const resolved = storageEnv(env);
  if (url.startsWith("/")) {
    return true;
  }
  const publicBase = resolved.S3_PUBLIC_BASE_URL;
  if (publicBase && url.startsWith(publicBase)) {
    return true;
  }
  if (isBucketObjectUrl(url, resolved)) {
    return true;
  }
  return storedObjectKey(url) !== null;
}

/**
 * `img` src for a session image. Relative paths and external avatars are used
 * as stored. An absolute link into this bucket is not: that host is private,
 * and an old host may be gone. The profile picture request supplies the view
 * path instead.
 */
export function sessionAvatarSrc(
  image: string | null | undefined,
  env?: StorageEnv
): string | undefined {
  const resolved = storageEnv(env);
  if (!image) {
    return undefined;
  }
  if (image.startsWith("/")) {
    return image;
  }
  const publicBase = resolved.S3_PUBLIC_BASE_URL;
  if (publicBase && image.startsWith(publicBase)) {
    return image;
  }
  if (storedObjectKey(image) || isBucketObjectUrl(image, resolved)) {
    return undefined;
  }
  return image;
}

export function isViewableStoredFile(file: {
  status: string;
  deletedAt: Date | null;
}): boolean {
  return (
    file.deletedAt == null &&
    (file.status === "uploaded" || file.status === "verified")
  );
}

export function fileMatchesImage(
  file: { id: string; key: string; httpUrl: string },
  image: string
): boolean {
  if (file.httpUrl === image) {
    return true;
  }
  const key = storedObjectKey(image);
  if (key && file.key === key) {
    return true;
  }
  const viewId = fileIdFromViewPath(image);
  return viewId === file.id;
}
