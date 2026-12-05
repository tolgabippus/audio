import assert from "node:assert/strict";
import type { Meeting } from "@/bindings";
import {
  ALL_TOPICS,
  NO_TOPIC,
  checkboxesForDisplay,
  durationMinutes,
  filterMeetings,
  formatTurnTime,
  groupMeetings,
  participantList,
  relativeAge,
} from "./meetings";

const meeting = (overrides: Partial<Meeting>): Meeting => ({
  id: "1",
  file_name: "handy-meeting-1.wav",
  history_id: 1,
  title: "",
  topic_id: null,
  kind: "online",
  started_at_ms: 0,
  duration_ms: 0,
  participants: "",
  notes: "",
  transcript: "",
  summary: "",
  ...overrides,
});

const kickoff = meeting({ id: "a", title: "Kickoff Projekt X", topic_id: 1 });
const weekly = meeting({
  id: "b",
  participants: "Anna, Ben",
  transcript: "[00:00:01] Andere: Das Angebot geht raus.",
});
const all = [kickoff, weekly];
const ids = (list: Meeting[]) => list.map((m) => m.id);

assert.deepEqual(ids(filterMeetings(all, { query: "", topic: ALL_TOPICS })), [
  "a",
  "b",
]);
assert.deepEqual(ids(filterMeetings(all, { query: "", topic: "1" })), ["a"]);
assert.deepEqual(ids(filterMeetings(all, { query: "", topic: NO_TOPIC })), [
  "b",
]);
// Every word has to match, in any field, ignoring case.
assert.deepEqual(
  ids(filterMeetings(all, { query: "anna angebot", topic: ALL_TOPICS })),
  ["b"],
);
assert.deepEqual(
  ids(filterMeetings(all, { query: "kickoff anna", topic: ALL_TOPICS })),
  [],
);
assert.deepEqual(
  ids(filterMeetings(all, { query: "  PROJEKT ", topic: ALL_TOPICS })),
  ["a"],
);

// The summary is searched too.
assert.deepEqual(
  ids(
    filterMeetings([meeting({ id: "c", summary: "- [ ] Qdrant migrieren" })], {
      query: "qdrant",
      topic: ALL_TOPICS,
    }),
  ),
  ["c"],
);

assert.equal(
  checkboxesForDisplay("## Aufgaben\n- [ ] Angebot\n  * [x] Preise\n- [ ]x"),
  "## Aufgaben\n- ☐ Angebot\n  * ☑ Preise\n- [ ]x",
);

assert.equal(durationMinutes(0), 1);
assert.equal(durationMinutes(89_000), 1);
assert.equal(durationMinutes(91_000), 2);

assert.equal(formatTurnTime(72_500), "00:01:12");
assert.equal(formatTurnTime(3_725_000), "01:02:05");
assert.equal(formatTurnTime(-1), "00:00:00");

// Groups: the last 30 days, then one per month, newest first.
const DAY = 86_400_000;
const now = new Date(2026, 11, 5, 12).getTime();
const at = (id: string, ms: number) => meeting({ id, started_at_ms: ms });
const groups = groupMeetings(
  [
    at("oct-18", new Date(2026, 9, 18, 10).getTime()),
    at("today", now - 1_000),
    at("oct-20", new Date(2026, 9, 20, 10).getTime()),
    at("two-weeks", now - 14 * DAY),
    at("sep", new Date(2026, 8, 3, 10).getTime()),
  ],
  now,
);
assert.deepEqual(
  groups.map((g) => [g.key, ids(g.meetings)]),
  [
    ["recent", ["today", "two-weeks"]],
    ["2026-9", ["oct-20", "oct-18"]],
    ["2026-8", ["sep"]],
  ],
);
assert.deepEqual(groupMeetings([], now), []);

assert.deepEqual(relativeAge(now - 30_000, now), { value: 0, unit: "minute" });
assert.deepEqual(relativeAge(now - 3 * 3_600_000, now), {
  value: 3,
  unit: "hour",
});
assert.deepEqual(relativeAge(now - 2 * DAY, now), { value: 2, unit: "day" });
assert.deepEqual(relativeAge(now - 15 * DAY, now), { value: 2, unit: "week" });
// A clock that went backwards is "now", not the future.
assert.deepEqual(relativeAge(now + 5_000, now), { value: 0, unit: "minute" });

assert.deepEqual(participantList(" Anna, Ben;\nCem ,, "), [
  "Anna",
  "Ben",
  "Cem",
]);
assert.deepEqual(participantList(""), []);

console.log("meetings: all assertions passed");
