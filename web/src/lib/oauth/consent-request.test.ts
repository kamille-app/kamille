import { describe, expect, it } from "vitest";
import { decisionBody, parseRequest } from "./consent-request";

describe("parseRequest", () => {
  it("reads each parameter once", () => {
    expect(
      parseRequest(
        "?client_id=app&redirect_uri=https%3A%2F%2Fclient.example%2Fcallback&state=a%2Bb+c&scope="
      )
    ).toEqual({
      client_id: "app",
      redirect_uri: "https://client.example/callback",
      state: "a+b c",
      scope: "",
    });
    expect(parseRequest("")).toEqual({});
  });

  it.each([
    "?client_id=one&client_id=two",
    "?client_id=one&client_id=one",
    "?redirect_uri=&scope=read&redirect_uri=x",
    "?redirect_uri=x&redirect%5Furi=y",
    "?other=1&other=2",
  ])("refuses a repeated name in %s", (search) => {
    expect(parseRequest(search)).toBeNull();
  });
});

describe("decisionBody", () => {
  const request = { client_id: "app", state: "a", scope: "read write" };

  it("is the server's request with the decision", () => {
    expect(
      decisionBody({ request, scopes: ["read", "write"] }, true, true)
    ).toEqual({ ...request, approve: true, grantedScope: "read write" });
  });

  it("grants writing only when it is asked for and allowed", () => {
    expect(
      decisionBody({ request, scopes: ["read", "write"] }, true, false)
        .grantedScope
    ).toBe("read");
    expect(
      decisionBody({ request, scopes: ["read"] }, true, true).grantedScope
    ).toBe("read");
  });
});
