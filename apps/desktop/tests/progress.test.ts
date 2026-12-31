import assert from "node:assert/strict";
import test from "node:test";
import {
  clampDone,
  formatBytes,
  formatDuration,
  pickIsoUpdate,
  resolveSettledDigest,
  shouldPollImageStatus,
  updateSpeedSample,
} from "../src/progress.ts";

test("pickIsoUpdate clears sha256 atomically when ISO path changes", () => {
  const prev = { custom: { iso: "/a.iso", sha256: "abc123" } };
  const changed = pickIsoUpdate(prev, "custom", "/b.iso");
  assert.equal(changed.changed, true);
  assert.deepEqual(changed.next.custom, { iso: "/b.iso", sha256: "" });

  const same = pickIsoUpdate(changed.next, "custom", "/b.iso");
  assert.equal(same.changed, false);
  assert.deepEqual(same.next.custom, { iso: "/b.iso", sha256: "" });

  const kept = pickIsoUpdate(prev, "custom", "/a.iso");
  assert.equal(kept.changed, false);
  assert.deepEqual(kept.next.custom, { iso: "/a.iso", sha256: "abc123" });
});

test("resolveSettledDigest never leaks another profile's debounced digest", () => {
  assert.equal(
    resolveSettledDigest({ profile: "custom", value: "deadbeef" }, "windows-11", true),
    "",
  );
  assert.equal(
    resolveSettledDigest({ profile: "custom", value: "deadbeef" }, "custom", true),
    "deadbeef",
  );
  assert.equal(
    resolveSettledDigest({ profile: "custom", value: "deadbeef" }, "custom", false),
    "",
  );
});

test("shouldPollImageStatus stops immediately once external download finishes", () => {
  assert.equal(shouldPollImageStatus(true, false), true);
  assert.equal(shouldPollImageStatus(true, true), false);
  assert.equal(shouldPollImageStatus(false, false), false);
  assert.equal(shouldPollImageStatus(false, true), false);
});

test("updateSpeedSample keeps rate across copying/verifying within same step and clears on stall", () => {
  const s1 = updateSpeedSample(null, { phase: "copying", step: 5, done: 0, total: 3000 }, 1000);
  assert.equal(s1.speedBps, null);

  const s2 = updateSpeedSample(s1.sample, { phase: "copying", step: 5, done: 1000, total: 3000 }, 2000);
  assert.equal(s2.speedBps, 1000);
  assert.equal(s2.etaSec, 2);

  // Flipping copying -> verifying inside Windows Setup step 5 must NOT reset throughput.
  const s3 = updateSpeedSample(s2.sample, { phase: "verifying", step: 5, done: 2000, total: 3000 }, 3000);
  assert.ok(s3.speedBps !== null && s3.speedBps > 0);
  assert.ok(s3.etaSec !== null && s3.etaSec > 0);

  // Stall with unchanged done clears stale speed/ETA after threshold.
  const stalled = updateSpeedSample(s3.sample, { phase: "verifying", step: 5, done: 2000, total: 3000 }, 9000);
  assert.equal(stalled.speedBps, null);
  assert.equal(stalled.etaSec, null);
});

test("formatBytes, formatDuration, and clampDone handle boundaries", () => {
  assert.equal(formatBytes(512 * 1024), "1 MiB");
  assert.equal(formatBytes(2 * 1024 * 1024 * 1024), "2.00 GiB");
  assert.equal(formatDuration(45), "45s");
  assert.equal(formatDuration(75), "1m 15s");
  assert.equal(formatDuration(3660), "1h 1m");
  assert.equal(clampDone(120, 100), 100);
  assert.equal(clampDone(40, 100), 40);
});
