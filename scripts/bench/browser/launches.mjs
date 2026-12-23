// Which launches of a run are already recorded and which still count.
// Kept apart from run.mjs so it can be tested without a browser:
//   node --test scripts/bench/browser/launches.test.mjs

/** Sample lines of `samples.jsonl` → key → attempt → measure → sample. */
export function recordedLaunches(lines) {
  const recorded = new Map();
  for (const line of lines.filter(Boolean)) {
    const s = JSON.parse(line);
    const key = launchKey(s.version, s.view, s.covers, s.rep);
    if (!recorded.has(key)) recorded.set(key, new Map());
    const attempts = recorded.get(key);
    if (!attempts.has(s.attempt)) attempts.set(s.attempt, new Map());
    attempts.get(s.attempt).set(s.measure, s);
  }
  return recorded;
}

export const launchKey = (version, view, covers, rep) => `${version} ${view} ${covers} ${rep}`;

/** As `launch_problems` in summarize.py. `reached` is the expected scroll ends, as JSON. */
export const isValid = (launch, reached) =>
  !launch.has("failure") &&
  launch.get("first_albums_ms")?.value != null &&
  JSON.stringify(launch.get("scroll_reached")?.values) === reached;

export const isDone = (recorded, key, reached) =>
  [...(recorded.get(key)?.values() ?? [])].some((launch) => isValid(launch, reached));

/** A number used twice would merge the samples of two launches. */
export const nextAttempt = (recorded, key) => Math.max(0, ...(recorded.get(key)?.keys() ?? [])) + 1;

/**
 * What to do for one pair (unprepared, then prepared in the same browser
 * profile). Nothing when the prepared launch is done. Otherwise both run,
 * because the prepared launch starts from what the unprepared one left in the
 * profile; but an unprepared launch that already has a valid recording is not
 * recorded a second time, or it would count twice in the figures.
 */
export function pairPlan(recorded, version, view, rep, reached) {
  if (isDone(recorded, launchKey(version, view, "prepared", rep), reached)) return [];
  return ["unprepared", "prepared"].map((covers) => {
    const key = launchKey(version, view, covers, rep);
    return { covers, record: !isDone(recorded, key, reached), attempt: nextAttempt(recorded, key) };
  });
}
