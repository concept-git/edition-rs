import { test } from "node:test";
import assert from "node:assert/strict";
import { ApiClient, ApiError } from "./client.ts";
test("bearer, request body and retry key reach the API unchanged", async () => {
  let calls = 0;
  const transport: typeof fetch = async (input, init) => {
    calls++;
    assert.equal(input, "/backend/resource");
    const headers = new Headers(init?.headers);
    assert.equal(headers.get("Authorization"), "Bearer secret");
    assert.equal(headers.get("Idempotency-Key"), "attempt-1");
    assert.equal(init?.body, '{"revision":4}');
    return new Response('{"ok":true}');
  };
  const api = new ApiClient(
    () => "secret",
    () => {},
    transport,
  );
  await api.request("/resource", {
    method: "PUT",
    body: { revision: 4 },
    key: "attempt-1",
  });
  assert.equal(calls, 1);
});
test("revision conflict preserves server page and never automatically retries", async () => {
  let calls = 0;
  const api = new ApiClient(
    () => undefined,
    () => {},
    async () => {
      calls++;
      return new Response(
        JSON.stringify({
          code: "revision_conflict",
          page: { revision: 8 },
          detail: "stale",
        }),
        { status: 409 },
      );
    },
  );
  await assert.rejects(
    api.request("/page", { method: "PUT" }),
    (e: unknown) =>
      e instanceof ApiError &&
      e.status === 409 &&
      (e.problem.page as { revision: number }).revision === 8,
  );
  assert.equal(calls, 1);
});
test("401 reports expired session; 403 does not", async () => {
  let expired = 0;
  for (const status of [401, 403]) {
    const api = new ApiClient(
      () => undefined,
      () => expired++,
      async () => new Response('{"detail":"denied"}', { status }),
    );
    await assert.rejects(api.request("/me"));
  }
  assert.equal(expired, 1);
});
