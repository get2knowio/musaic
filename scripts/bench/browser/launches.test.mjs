import assert from "node:assert/strict";
import { test } from "node:test";

import { isDone, launchKey, nextAttempt, pairPlan, recordedLaunches } from "./launches.mjs";

const REACHED = JSON.stringify(["z", "a"]);
const good = (covers, attempt, rep = 1) =>
  [
    { measure: "first_albums_ms", value: 400 },
    { measure: "scroll_reached", values: ["z", "a"] },
  ].map((s) => JSON.stringify({ version: "candidate", view: "rows", covers, rep, attempt, ...s }));
const failed = (covers, attempt, rep = 1) => [
  JSON.stringify({ version: "candidate", view: "rows", covers, rep, attempt, measure: "failure", value: "timed out" }),
];
const plan = (lines) => pairPlan(recordedLaunches(lines), "candidate", "rows", 1, REACHED);

test("a pair never run records both launches as attempt 1", () => {
  assert.deepEqual(plan([]), [
    { covers: "unprepared", record: true, attempt: 1 },
    { covers: "prepared", record: true, attempt: 1 },
  ]);
});

test("a finished pair is left alone", () => {
  assert.deepEqual(plan([...good("unprepared", 1), ...good("prepared", 1)]), []);
});

test("a failed prepared launch is repeated; its valid unprepared one runs unrecorded", () => {
  assert.deepEqual(plan([...good("unprepared", 1), ...failed("prepared", 1)]), [
    { covers: "unprepared", record: false, attempt: 2 },
    { covers: "prepared", record: true, attempt: 2 },
  ]);
});

test("a failed unprepared launch is recorded again under a new number", () => {
  assert.deepEqual(plan([...failed("unprepared", 1), ...failed("prepared", 1)]), [
    { covers: "unprepared", record: true, attempt: 2 },
    { covers: "prepared", record: true, attempt: 2 },
  ]);
});

test("a launch that did not reach both ends is not done", () => {
  const short = [
    JSON.stringify({ version: "candidate", view: "rows", covers: "prepared", rep: 1, attempt: 1, measure: "first_albums_ms", value: 1 }),
    JSON.stringify({ version: "candidate", view: "rows", covers: "prepared", rep: 1, attempt: 1, measure: "scroll_reached", values: ["m", "a"] }),
  ];
  const recorded = recordedLaunches(short);
  const key = launchKey("candidate", "rows", "prepared", 1);
  assert.equal(isDone(recorded, key, REACHED), false);
  assert.equal(nextAttempt(recorded, key), 2);
});

test("other repetitions do not count for this one", () => {
  assert.equal(plan([...good("unprepared", 1, 2), ...good("prepared", 1, 2)]).length, 2);
});
