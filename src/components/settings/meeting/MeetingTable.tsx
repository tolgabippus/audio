import React, { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  ChevronDown,
  ChevronRight,
  Clock,
  Filter,
  MonitorSpeaker,
  Search,
  Tag,
  Type,
  Users,
  X,
} from "lucide-react";
import type { Meeting, MeetingTopic } from "@/bindings";
import { useTranscriptionJobsStore } from "@/stores/transcriptionJobsStore";
import { Input } from "../../ui/Input";
import { Select } from "../../ui/Select";
import {
  ALL_TOPICS,
  NO_TOPIC,
  filterMeetings,
  groupMeetings,
  participantList,
  relativeAge,
  type MeetingGroup,
} from "./meetings";

/** Title, participants, created, topic. */
const COLUMNS =
  "grid grid-cols-[minmax(0,2.4fr)_minmax(0,1.4fr)_minmax(0,1fr)_minmax(0,1fr)] gap-3";
/** How many participants a row names before "+N". */
const SHOWN_PARTICIPANTS = 2;

interface MeetingTableProps {
  meetings: Meeting[];
  topics: MeetingTopic[];
  loading: boolean;
  onOpen: (id: string) => void;
  summarizing: Set<string>;
}

/** Every meeting as a table, grouped into the last 30 days and by month. */
export const MeetingTable: React.FC<MeetingTableProps> = ({
  meetings,
  topics,
  loading,
  onOpen,
  summarizing,
}) => {
  const { t, i18n } = useTranslation();
  const jobs = useTranscriptionJobsStore((state) => state.jobs);
  const [query, setQuery] = useState("");
  const [topic, setTopic] = useState(ALL_TOPICS);
  const [searching, setSearching] = useState(false);
  const [filtering, setFiltering] = useState(false);
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());

  const groups = useMemo(
    () => groupMeetings(filterMeetings(meetings, { query, topic }), Date.now()),
    [meetings, query, topic],
  );
  const topicNames = useMemo(
    () => new Map(topics.map((tp) => [tp.id, tp.name])),
    [topics],
  );
  const relative = useMemo(
    () => new Intl.RelativeTimeFormat(i18n.language, { numeric: "auto" }),
    [i18n.language],
  );
  const shortDate = useMemo(
    () =>
      new Intl.DateTimeFormat(i18n.language, {
        day: "numeric",
        month: "short",
      }),
    [i18n.language],
  );
  const monthName = useMemo(
    () =>
      new Intl.DateTimeFormat(i18n.language, {
        month: "long",
        year: "numeric",
      }),
    [i18n.language],
  );

  const groupTitle = (group: MeetingGroup) =>
    group.kind === "recent"
      ? t("settings.meeting.page.last30Days")
      : monthName.format(new Date(group.year, group.month, 1));

  const created = (group: MeetingGroup, meeting: Meeting) => {
    if (group.kind === "month") {
      return shortDate.format(new Date(meeting.started_at_ms));
    }
    const { value, unit } = relativeAge(meeting.started_at_ms, Date.now());
    return relative.format(-value, unit);
  };

  const status = (meeting: Meeting): string | null => {
    const job =
      meeting.history_id === null ? undefined : jobs[meeting.history_id];
    if (job?.state === "running")
      return t("settings.meeting.list.transcribing", { percent: job.percent });
    if (job?.state === "queued") return t("settings.meeting.list.queued");
    if (summarizing.has(meeting.id))
      return t("settings.meeting.summary.running");
    if (meeting.history_id === null) return t("settings.meeting.list.noEntry");
    if (meeting.transcript.trim() === "")
      return t("settings.meeting.list.noText");
    return null;
  };

  const toggle = (key: string) =>
    setCollapsed((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });

  const topicOptions = [
    { value: ALL_TOPICS, label: t("settings.meeting.list.allTopics") },
    { value: NO_TOPIC, label: t("settings.meeting.noTopic") },
    ...topics.map((tp) => ({ value: String(tp.id), label: tp.name })),
  ];
  const filtered = query.trim() !== "" || topic !== ALL_TOPICS;

  let body: React.ReactNode;
  if (loading) {
    body = <Empty text={t("settings.meeting.list.loading")} />;
  } else if (meetings.length === 0) {
    body = <Empty text={t("settings.meeting.list.empty")} />;
  } else if (groups.length === 0) {
    body = <Empty text={t("settings.meeting.list.noMatch")} />;
  } else {
    body = groups.map((group) => {
      const open = !collapsed.has(group.key);
      return (
        <section key={group.key} className="pt-2">
          <button
            type="button"
            onClick={() => toggle(group.key)}
            aria-expanded={open}
            className="flex items-center gap-1.5 px-1 py-1.5 text-sm font-semibold hover:text-logo-primary"
          >
            {open ? (
              <ChevronDown className="w-4 h-4" />
            ) : (
              <ChevronRight className="w-4 h-4" />
            )}
            {groupTitle(group)}
            <span className="font-normal text-ink-3">
              {group.meetings.length}
            </span>
          </button>
          {open && (
            <div role="table">
              <div
                role="row"
                className={`${COLUMNS} px-3 py-2 border-b border-line text-xs text-ink-3`}
              >
                <ColumnHead
                  icon={Type}
                  label={t("settings.meeting.fields.title")}
                />
                <ColumnHead
                  icon={Users}
                  label={t("settings.meeting.fields.participants")}
                />
                <ColumnHead
                  icon={Clock}
                  label={t("settings.meeting.page.created")}
                />
                <ColumnHead
                  icon={Tag}
                  label={t("settings.meeting.fields.topic")}
                />
              </div>
              {group.meetings.map((meeting) => {
                const KindIcon =
                  meeting.kind === "online" ? MonitorSpeaker : Users;
                const people = participantList(meeting.participants);
                const more = people.length - SHOWN_PARTICIPANTS;
                const topicName =
                  meeting.topic_id === null
                    ? null
                    : topicNames.get(meeting.topic_id);
                const note = status(meeting);
                return (
                  <button
                    key={meeting.id}
                    type="button"
                    role="row"
                    onClick={() => onOpen(meeting.id)}
                    className={`${COLUMNS} w-full items-center px-3 py-2.5 border-b border-line text-start text-sm hover:bg-logo-primary/10 transition-colors`}
                  >
                    <span
                      role="cell"
                      className="flex items-center gap-2 min-w-0"
                    >
                      <KindIcon className="w-4 h-4 shrink-0 text-ink-3" />
                      <span className="truncate font-medium">
                        {meeting.title.trim() || t("settings.meeting.untitled")}
                      </span>
                      {note && (
                        <span className="shrink-0 truncate rounded bg-wash px-1.5 py-0.5 text-xs font-normal text-ink-2">
                          {note}
                        </span>
                      )}
                    </span>
                    <span role="cell" className="truncate text-ink-2">
                      {people.slice(0, SHOWN_PARTICIPANTS).join(", ")}
                      {more > 0 && ` +${more}`}
                    </span>
                    <span role="cell" className="truncate text-ink-2">
                      {created(group, meeting)}
                    </span>
                    <span role="cell" className="min-w-0">
                      {topicName && (
                        <span className="inline-block max-w-full truncate rounded-full bg-logo-primary/15 px-2 py-0.5 text-xs">
                          {topicName}
                        </span>
                      )}
                    </span>
                  </button>
                );
              })}
            </div>
          )}
        </section>
      );
    });
  }

  return (
    <div>
      <div className="flex items-center gap-1 border-b border-line pb-2">
        <h2 className="flex-1 text-sm font-medium text-ink-2">
          {t("settings.meeting.page.notes")}
        </h2>
        {searching && (
          <Input
            variant="compact"
            type="search"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            placeholder={t("settings.meeting.list.search")}
            aria-label={t("settings.meeting.list.search")}
            className="w-56"
            autoFocus
          />
        )}
        {filtering && (
          <Select
            className="w-44"
            value={topic}
            options={topicOptions}
            isClearable={false}
            onChange={(value) => setTopic(value ?? ALL_TOPICS)}
          />
        )}
        <ToolbarButton
          active={filtering || topic !== ALL_TOPICS}
          label={t("settings.meeting.page.filter")}
          onClick={() => setFiltering((on) => !on)}
        >
          <Filter className="w-4 h-4" />
        </ToolbarButton>
        <ToolbarButton
          active={searching || query !== ""}
          label={t("settings.meeting.list.search")}
          onClick={() => setSearching((on) => !on)}
        >
          <Search className="w-4 h-4" />
        </ToolbarButton>
        {filtered && (
          <ToolbarButton
            active={false}
            label={t("settings.meeting.page.clearFilter")}
            onClick={() => {
              setQuery("");
              setTopic(ALL_TOPICS);
              setSearching(false);
              setFiltering(false);
            }}
          >
            <X className="w-4 h-4" />
          </ToolbarButton>
        )}
      </div>
      {body}
    </div>
  );
};

const Empty: React.FC<{ text: string }> = ({ text }) => (
  <p className="px-3 py-8 text-sm text-center text-ink-2">{text}</p>
);

const ColumnHead: React.FC<{ icon: typeof Users; label: string }> = ({
  icon: Icon,
  label,
}) => (
  <span role="columnheader" className="flex items-center gap-1.5 truncate">
    <Icon className="w-3.5 h-3.5 shrink-0" />
    {label}
  </span>
);

const ToolbarButton: React.FC<
  React.PropsWithChildren<{
    active: boolean;
    label: string;
    onClick: () => void;
  }>
> = ({ active, label, onClick, children }) => (
  <button
    type="button"
    onClick={onClick}
    title={label}
    aria-label={label}
    aria-pressed={active}
    className={`rounded-md p-1.5 transition-colors hover:bg-logo-primary/10 ${
      active ? "text-logo-primary" : "text-ink-2"
    }`}
  >
    {children}
  </button>
);
