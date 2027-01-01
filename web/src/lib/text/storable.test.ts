import { describe, expect, it } from "vitest";
import { expectLinearTime, SPEED_TEST_TIMEOUT } from "@/test/growth";
import { parseStorableJson } from "./storable";

describe("parseStorableJson", () => {
  it.each([
    [String.raw`"a\u0000b"`, "ab"],
    [String.raw`"\u0000\u0000"`, ""],
    [
      String.raw`{"a\u0000b":["\u0000c",{"d":"\u0000"}]}`,
      { ab: ["c", { d: "" }] },
    ],
    [String.raw`"half \ud83c"`, "half \ufffd"],
    [String.raw`"\uDF9E half"`, "\ufffd half"],
    [String.raw`"\ud83c\ud83c\udf9e"`, "\ufffd🎞"],
    [String.raw`{"a\u0000":1,"a":2}`, { a: 2 }],
    // Taking out what is between them must not make a pair of two halves.
    [String.raw`"\ud83c\u0000\udf9e"`, "\ufffd\ufffd"],
  ])("makes %s storable", (text, value) => {
    expect(parseStorableJson(text)).toEqual(value);
  });

  it.each([
    String.raw`"\ud83c\udf9e 🎞 \u00e9 \uFFFD \n \" \/"`,
    // An escaped backslash, and then plain text.
    String.raw`"C:\\u0000 \\ud83c"`,
    String.raw`"\\\\u0000"`,
    `{"a":[1,-2.5e3,true,null,{"":""}]}`,
    "7",
  ])("reads %s as JSON.parse does", (text) => {
    expect(parseStorableJson(text)).toEqual(JSON.parse(text));
  });

  it.each(["", "{", String.raw`{\u0000"a":1}`, String.raw`"\U0000"`, '"a\0b"'])(
    "refuses %j as JSON.parse does",
    (text) => {
      expect(() => parseStorableJson(text)).toThrow(SyntaxError);
    }
  );

  it(
    "takes no longer than its length for many escapes",
    () => {
      for (const part of [
        String.raw`\u0000`,
        String.raw`\ud83c`,
        String.raw`\ud83c\udf9e`,
        String.raw`\\`,
      ]) {
        expectLinearTime(
          part,
          (times) => `"${part.repeat(12_500 * times)}"`,
          parseStorableJson
        );
      }
    },
    SPEED_TEST_TIMEOUT
  );
});
