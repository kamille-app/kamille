import { randomUUID, createHash } from "node:crypto";
import {
  normaliseExerciseName,
  storedExerciseName,
} from "@/lib/fitness/exercise-vocabulary";

export const AUTOMATIC_CUSTOM_PREFIX = "auto:";

const CATALOG_NAMESPACE = "c1a0e5e1-7b3a-4d2e-9f10-6a8b0c4d2e11";
const CUSTOM_NAMESPACE = "d2b1f6f2-8c4b-4e3f-a021-7b9c1d5e3f22";

/** RFC 4122 UUID version 5. The same name and namespace always yield the same id. */
export function uuidV5(name: string, namespace: string): string {
  const namespaceBytes = Buffer.from(namespace.replaceAll("-", ""), "hex");
  if (namespaceBytes.length !== 16) {
    throw new Error("UUID namespace must be 16 bytes");
  }
  const hash = createHash("sha1")
    .update(namespaceBytes)
    .update(name, "utf8")
    .digest();
  const bytes = Buffer.from(hash.subarray(0, 16));
  bytes[6] = (bytes[6]! & 0x0f) | 0x50;
  bytes[8] = (bytes[8]! & 0x3f) | 0x80;
  const hex = bytes.toString("hex");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

export function catalogExerciseId(externalId: string): string {
  return uuidV5(`catalog:${externalId}`, CATALOG_NAMESPACE);
}

export function customExerciseId(userId: string, name: string): string {
  return uuidV5(
    `custom:${userId}:${normaliseExerciseName(name)}`,
    CUSTOM_NAMESPACE
  );
}

/** Id for a custom exercise the user creates in Kamille. Not derived from the name. */
export function newCustomExerciseId(): string {
  return randomUUID();
}

export function isAutomaticCustomExternalId(externalId: string): boolean {
  return externalId.startsWith(AUTOMATIC_CUSTOM_PREFIX);
}

export function automaticCustomExternalId(name: string): string {
  return `${AUTOMATIC_CUSTOM_PREFIX}${normaliseExerciseName(storedExerciseName(name))}`;
}

export function automaticCustomExerciseId(
  userId: string,
  name: string
): string {
  return uuidV5(
    `${userId}:${automaticCustomExternalId(name)}`,
    CUSTOM_NAMESPACE
  );
}
