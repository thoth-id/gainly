import assert from "node:assert/strict";
import { test } from "node:test";
import { connectionBadge } from "./connection.ts";

test("the connection badge follows the status", () => {
  assert.equal(connectionBadge("online").tone, "success");
  assert.equal(connectionBadge("connecting").tone, "warning");
  assert.equal(connectionBadge("offline").tone, "danger");
});
