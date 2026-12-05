import React, { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { CalendarDays, Circle } from "lucide-react";
import { commands, type CalendarEvent } from "@/bindings";
import { notify } from "@/stores/noticeStore";
import { Button } from "../../ui/Button";
import { useMeetingState } from "./useMeetings";

/** How often the list is read again, so events move on as time passes. */
const REFRESH_MS = 60_000;
/** An event can be recorded this long before it starts. */
const EARLY_START_MS = 10 * 60_000;
/** How many attendees an event names before "+N". */
const SHOWN_ATTENDEES = 3;

/** Whether calendars are connected, and today's and tomorrow's events. */
const useUpcoming = () => {
  const [connected, setConnected] = useState<boolean | null>(null);
  const [events, setEvents] = useState<CalendarEvent[]>([]);

  const load = useCallback(async () => {
    const status = await commands.getCalendarStatus();
    const on =
      status.status === "ok" &&
      status.data.enabled &&
      status.data.access === "granted";
    setConnected(status.status === "ok" ? on : false);
    if (!on) {
      setEvents([]);
      return;
    }
    const result = await commands.getUpcomingEvents();
    if (result.status === "ok") setEvents(result.data);
  }, []);

  useEffect(() => {
    load();
    const timer = window.setInterval(load, REFRESH_MS);
    return () => window.clearInterval(timer);
  }, [load]);

  return { connected, events, reload: load };
};

interface UpcomingEventsProps {
  onOpenSettings: () => void;
}

/** Today's and tomorrow's calendar events, the current one recordable. */
export const UpcomingEvents: React.FC<UpcomingEventsProps> = ({
  onOpenSettings,
}) => {
  const { t, i18n } = useTranslation();
  const { connected, events, reload } = useUpcoming();
  const { recording } = useMeetingState();
  const [connecting, setConnecting] = useState(false);

  const time = useMemo(
    () =>
      new Intl.DateTimeFormat(i18n.language, {
        hour: "2-digit",
        minute: "2-digit",
      }),
    [i18n.language],
  );
  const day = useMemo(
    () => new Intl.DateTimeFormat(i18n.language, { weekday: "short" }),
    [i18n.language],
  );

  const connect = async () => {
    setConnecting(true);
    const result = await commands.connectCalendar();
    setConnecting(false);
    if (result.status === "error") {
      notify({
        title: t("settings.meeting.calendar.connectFailed", {
          error: result.error,
        }),
      });
    } else if (result.data.access !== "granted") {
      notify({ title: t("settings.meeting.calendar.denied") });
    }
    reload();
  };

  const record = async (event: CalendarEvent) => {
    const last = await commands.getLastMeetingOptions();
    const result = await commands.startMeeting({
      kind: last.status === "ok" ? last.data.kind : "online",
      topic_id: last.status === "ok" ? last.data.topic_id : null,
      title: event.title,
      participants: event.attendees.join(", "),
    });
    if (result.status === "error") {
      notify({
        title: t("settings.meeting.startFailed", { error: result.error }),
      });
    }
  };

  if (connected === null) return null;

  if (!connected) {
    return (
      <div className="flex items-center gap-4 rounded-lg border border-line px-4 py-4">
        <CalendarDays className="w-8 h-8 shrink-0 text-ink-3" />
        <div className="flex-1 min-w-0">
          <p className="text-sm font-medium">
            {t("settings.meeting.calendar.connectTitle")}
          </p>
          <p className="text-xs text-ink-2">
            {t("settings.meeting.calendar.connectDescription")}
          </p>
        </div>
        <Button
          variant="secondary"
          size="sm"
          onClick={connect}
          disabled={connecting}
        >
          {t("settings.meeting.calendar.connect")}
        </Button>
      </div>
    );
  }

  const now = Date.now();
  const today = new Date().toDateString();

  return (
    <div>
      <div className="flex items-center gap-2 pb-2">
        <h2 className="flex-1 flex items-center gap-1.5 text-sm font-medium text-ink-2">
          <CalendarDays className="w-4 h-4" />
          {t("settings.meeting.calendar.upcoming")}
        </h2>
        <button
          type="button"
          onClick={onOpenSettings}
          className="text-xs text-ink-3 hover:text-logo-primary"
        >
          {t("settings.meeting.calendar.choose")}
        </button>
      </div>
      <div className="rounded-lg border border-line divide-y divide-line">
        {events.length === 0 && (
          <p className="px-4 py-4 text-sm text-ink-2">
            {t("settings.meeting.calendar.none")}
          </p>
        )}
        {events.map((event) => {
          const live =
            event.start_ms - EARLY_START_MS <= now && now < event.end_ms;
          const start = new Date(event.start_ms);
          const people = event.attendees;
          const more = people.length - SHOWN_ATTENDEES;
          return (
            <div
              key={`${event.id}-${event.start_ms}`}
              className="flex items-center gap-3 px-4 py-2.5"
            >
              <span
                className={`w-1 self-stretch rounded-full ${live ? "bg-error" : "bg-line-strong"}`}
              />
              <div className="flex-1 min-w-0">
                <p className="truncate text-sm font-medium">{event.title}</p>
                <p className="truncate text-xs text-ink-2">
                  {start.toDateString() !== today && `${day.format(start)} `}
                  {time.format(start)}–{time.format(new Date(event.end_ms))}
                  {" · "}
                  {event.calendar_title}
                  {people.length > 0 &&
                    ` · ${people.slice(0, SHOWN_ATTENDEES).join(", ")}${more > 0 ? ` +${more}` : ""}`}
                </p>
              </div>
              {live && !recording && (
                <Button size="sm" onClick={() => record(event)}>
                  <span className="flex items-center gap-1.5">
                    <Circle className="w-3 h-3 fill-current" />
                    {t("settings.meeting.calendar.record")}
                  </span>
                </Button>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
};
