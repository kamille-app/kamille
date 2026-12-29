import { describe, expect, it } from "vitest";
import { SignUpRequestError, signUpStep } from "./sign-up-client";

function respond(status: number, body: unknown, headers: HeadersInit = {}) {
  return (async () =>
    new Response(JSON.stringify(body), {
      status,
      headers: { "Content-Type": "application/json", ...headers },
    })) as unknown as typeof fetch;
}

describe("signUpStep", () => {
  it("posts JSON to the step's route and returns the body", async () => {
    let seen: { url: string; init?: RequestInit } | null = null;
    const fetchImpl = (async (url: string, init?: RequestInit) => {
      seen = { url, init };
      return Response.json({ ok: true, resendAfter: 60 });
    }) as unknown as typeof fetch;
    await expect(
      signUpStep("send", { email: "a@example.com" }, fetchImpl)
    ).resolves.toEqual({ ok: true, resendAfter: 60 });
    expect(seen!.url).toBe("/api/auth/sign-up/code/send");
    expect(seen!.init?.credentials).toBe("same-origin");
  });

  it("carries our error code, message and tries left", async () => {
    const error = await signUpStep(
      "verify",
      {},
      respond(400, {
        code: "WRONG_CODE",
        message: "That code isn't right. 2 tries left.",
        triesLeft: 2,
      })
    ).catch((caught) => caught);
    expect(error).toBeInstanceOf(SignUpRequestError);
    expect(error).toMatchObject({
      code: "WRONG_CODE",
      triesLeft: 2,
      message: "That code isn't right. 2 tries left.",
    });
  });

  it("words better-auth's own rate limit plainly", async () => {
    const error = await signUpStep(
      "verify",
      {},
      respond(
        429,
        { message: "Too many requests. Please try again later." },
        { "X-Retry-After": "7" }
      )
    ).catch((caught) => caught);
    expect(error).toMatchObject({
      code: "UNKNOWN",
      status: 429,
      retryAfter: 7,
      message: "Too many tries. Wait 7 seconds and try again.",
    });
  });

  it("reports a network failure", async () => {
    const fetchImpl = (async () => {
      throw new TypeError("Failed to fetch");
    }) as unknown as typeof fetch;
    await expect(signUpStep("finish", {}, fetchImpl)).rejects.toMatchObject({
      code: "NETWORK",
    });
  });
});
