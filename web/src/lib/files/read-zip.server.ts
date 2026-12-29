/**
 * Reads the few files Kamille wants from a zip that someone sent.
 *
 * Everything a zip says about itself can be a lie, and a few kilobytes can
 * unpack to gigabytes. So this trusts no size: a file is unpacked by zlib,
 * which stops as soon as there is more than the zip said, and the same bytes
 * can not be used for two files. The work is then never more than what the
 * caller allowed after looking at the sizes in `listZip`.
 *
 * Only plain zips: no passwords, no parts, and no Zip64, which is for files
 * larger than 4 GB.
 */
import { inflateRawSync } from "node:zlib";

const MESSAGES = {
  damaged: "The zip is damaged.",
  encrypted: "The zip has a password.",
  zip64: "The zip is a Zip64.",
};

export class ZipError extends Error {
  override name = "ZipError";
  constructor(readonly reason: keyof typeof MESSAGES) {
    super(MESSAGES[reason]);
  }
}

export type ZipEntry = {
  name: string;
  /** What the zip says the file is once unpacked. `unpack` holds it to that. */
  size: number;
  /** Throws `ZipError` when the file is not what the zip says. */
  unpack: () => Uint8Array;
};

const END = 0x06054b50;
const END_BYTES = 22;
/** Comes right before the end record of a Zip64, and only of that. */
const ZIP64 = 0x07064b50;
const ZIP64_BYTES = 20;
const MAX_COMMENT = 0xffff;
const LISTED = 0x02014b50;
const LISTED_BYTES = 46;
const LOCAL = 0x04034b50;
const LOCAL_BYTES = 30;
const ENCRYPTED = 1;
const UTF8_NAME = 1 << 11;
const STORED = 0;
const DEFLATED = 8;

const broken = () => new ZipError("damaged");

/** What is in the zip. Nothing is unpacked yet. */
export function listZip(
  bytes: Uint8Array,
  options: { maxEntries: number; tooMany: () => Error }
): ZipEntry[] {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const end = findEnd(view);
  if (end >= ZIP64_BYTES && view.getUint32(end - ZIP64_BYTES, true) === ZIP64) {
    throw new ZipError("zip64");
  }
  const count = view.getUint16(end + 10, true);
  const start = view.getUint32(end + 16, true);
  if (count > options.maxEntries) {
    throw options.tooMany();
  }

  const entries: ZipEntry[] = [];
  const used: { from: number; to: number }[] = [];
  let at = start;
  for (let index = 0; index < count; index += 1) {
    if (at + LISTED_BYTES > end || view.getUint32(at, true) !== LISTED) {
      throw broken();
    }
    const flags = view.getUint16(at + 8, true);
    const method = view.getUint16(at + 10, true);
    const packedSize = view.getUint32(at + 20, true);
    const size = view.getUint32(at + 24, true);
    const nameLength = view.getUint16(at + 28, true);
    const local = view.getUint32(at + 42, true);
    const next =
      at +
      LISTED_BYTES +
      nameLength +
      view.getUint16(at + 30, true) +
      view.getUint16(at + 32, true);
    if (
      next > end ||
      local + LOCAL_BYTES > start ||
      view.getUint32(local, true) !== LOCAL
    ) {
      throw broken();
    }
    const nameAt = at + LISTED_BYTES;
    const name = new TextDecoder(flags & UTF8_NAME ? "utf-8" : "latin1").decode(
      bytes.subarray(nameAt, nameAt + nameLength)
    );
    const from =
      local +
      LOCAL_BYTES +
      view.getUint16(local + 26, true) +
      view.getUint16(local + 28, true);
    const to = from + packedSize;
    if (to > start) {
      throw broken();
    }
    used.push({ from: local, to });
    entries.push({
      name,
      size,
      unpack: () => {
        if (flags & ENCRYPTED) {
          throw new ZipError("encrypted");
        }
        return unpack(bytes.subarray(from, to), method, size);
      },
    });
    at = next;
  }

  used.sort((a, b) => a.from - b.from);
  if (used.some(({ from }, index) => index > 0 && from < used[index - 1]!.to)) {
    throw broken();
  }
  return entries;
}

/** The record at the end, before a comment that is almost never there. */
function findEnd(view: DataView): number {
  const last = view.byteLength - END_BYTES;
  for (let at = last; at >= Math.max(0, last - MAX_COMMENT); at -= 1) {
    if (view.getUint32(at, true) === END) {
      return at;
    }
  }
  throw broken();
}

function unpack(packed: Uint8Array, method: number, size: number): Uint8Array {
  if (method === STORED) {
    if (packed.byteLength !== size) {
      throw broken();
    }
    return packed;
  }
  if (method !== DEFLATED) {
    throw broken();
  }
  let file: Uint8Array;
  try {
    // Zero is not a limit that zlib takes.
    file = inflateRawSync(packed, { maxOutputLength: Math.max(size, 1) });
  } catch {
    throw broken();
  }
  if (file.byteLength !== size) {
    throw broken();
  }
  return file;
}
