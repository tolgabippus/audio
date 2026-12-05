import type { Meeting } from "@/bindings";

const MS_PER_SECOND = 1000;
const SECONDS_PER_MINUTE = 60;
const SECONDS_PER_HOUR = 3600;
const MS_PER_MINUTE = MS_PER_SECOND * SECONDS_PER_MINUTE;

/** Shown for a meeting without a topic in the topic filter. */
export const NO_TOPIC = "none";
/** The topic filter's "every meeting". */
export const ALL_TOPICS = "all";

export interface MeetingFilter {
  query: string;
  /** A topic id, {@link ALL_TOPICS} or {@link NO_TOPIC}. */
  topic: string;
}

const matchesTopic = (meeting: Meeting, topic: string) => {
  if (topic === ALL_TOPICS) return true;
  if (topic === NO_TOPIC) return meeting.topic_id === null;
  return String(meeting.topic_id) === topic;
};

/** Every word of `query` appears in the title, people, notes or transcript. */
const matchesQuery = (meeting: Meeting, query: string) => {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return true;
  const haystack = [
    meeting.title,
    meeting.participants,
    meeting.notes,
    meeting.summary,
    meeting.transcript,
  ]
    .join("\n")
    .toLowerCase();
  return words.every((word) => haystack.includes(word));
};

export const filterMeetings = (
  meetings: Meeting[],
  { query, topic }: MeetingFilter,
): Meeting[] =>
  meetings.filter((m) => matchesTopic(m, topic) && matchesQuery(m, query));

/**
 * A summary's checklist items as boxes: the Markdown renderer here doesn't
 * know task lists, so `- [ ] x` would show its brackets.
 */
export const checkboxesForDisplay = (markdown: string): string =>
  markdown
    .replace(/^(\s*[-*] )\[ \] /gm, "$1☐ ")
    .replace(/^(\s*[-*] )\[[xX]\] /gm, "$1☑ ");

/** A meeting's length in whole minutes, at least one. */
export const durationMinutes = (durationMs: number): number =>
  Math.max(1, Math.round(durationMs / MS_PER_MINUTE));

/** A turn's start in the recording, `hh:mm:ss` like the transcript. */
export const formatTurnTime = (startMs: number): string => {
  const total = Math.max(0, Math.floor(startMs / MS_PER_SECOND));
  const pad = (n: number) => n.toString().padStart(2, "0");
  const hours = Math.floor(total / SECONDS_PER_HOUR);
  const minutes = Math.floor((total % SECONDS_PER_HOUR) / SECONDS_PER_MINUTE);
  return `${pad(hours)}:${pad(minutes)}:${pad(total % SECONDS_PER_MINUTE)}`;
};

const MS_PER_HOUR = MS_PER_MINUTE * 60;
const MS_PER_DAY = MS_PER_HOUR * 24;
const DAYS_PER_WEEK = 7;
/** Meetings this recent are listed together, newest first, as "Last 30 days". */
const RECENT_DAYS = 30;

export type MeetingGroup =
  | { kind: "recent"; key: string; meetings: Meeting[] }
  | {
      kind: "month";
      key: string;
      year: number;
      /** 0 for January, as `Date` counts. */
      month: number;
      meetings: Meeting[];
    };

/**
 * The meetings of the last 30 days, then one group per calendar month,
 * newest first. Months are local to the computer.
 */
export const groupMeetings = (
  meetings: Meeting[],
  nowMs: number,
): MeetingGroup[] => {
  const sorted = [...meetings].sort(
    (a, b) => b.started_at_ms - a.started_at_ms,
  );
  const groups: MeetingGroup[] = [];
  const recent = sorted.filter(
    (m) => nowMs - m.started_at_ms < RECENT_DAYS * MS_PER_DAY,
  );
  if (recent.length > 0) {
    groups.push({ kind: "recent", key: "recent", meetings: recent });
  }
  for (const meeting of sorted.slice(recent.length)) {
    const date = new Date(meeting.started_at_ms);
    const year = date.getFullYear();
    const month = date.getMonth();
    const key = `${year}-${month}`;
    const last = groups[groups.length - 1];
    if (last?.kind === "month" && last.key === key) {
      last.meetings.push(meeting);
    } else {
      groups.push({ kind: "month", key, year, month, meetings: [meeting] });
    }
  }
  return groups;
};

/** How long ago `thenMs` was, in the largest whole unit, for "2 weeks ago". */
export const relativeAge = (
  thenMs: number,
  nowMs: number,
): { value: number; unit: "minute" | "hour" | "day" | "week" } => {
  const ago = Math.max(0, nowMs - thenMs);
  if (ago < MS_PER_HOUR) {
    return { value: Math.floor(ago / MS_PER_MINUTE), unit: "minute" };
  }
  if (ago < MS_PER_DAY) {
    return { value: Math.floor(ago / MS_PER_HOUR), unit: "hour" };
  }
  const days = Math.floor(ago / MS_PER_DAY);
  if (days < DAYS_PER_WEEK) return { value: days, unit: "day" };
  return { value: Math.floor(days / DAYS_PER_WEEK), unit: "week" };
};

/** A meeting's participants as a list. */
export const participantList = (participants: string): string[] =>
  participants
    .split(/[,;\n]/)
    .map((p) => p.trim())
    .filter(Boolean);
