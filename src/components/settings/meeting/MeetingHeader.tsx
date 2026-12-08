import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Circle, Settings2, Square } from "lucide-react";
import {
  commands,
  type MeetingKind,
  type MeetingStartOptions,
  type MeetingTopic,
} from "@/bindings";
import { useOsType } from "@/hooks/useOsType";
import { notify } from "@/stores/noticeStore";
import { Button } from "../../ui/Button";
import { Input } from "../../ui/Input";
import { formatElapsed } from "./elapsed";
import { KindPicker } from "./KindPicker";
import { TopicSelect } from "./TopicSelect";
import { useMeetingState } from "./useMeetings";

const TIMER_TICK_MS = 1000;

/** Milliseconds since `startedAtMs`, ticking once a second. */
const useElapsed = (startedAtMs: number | null): number => {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (startedAtMs === null) return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), TIMER_TICK_MS);
    return () => window.clearInterval(timer);
  }, [startedAtMs]);
  return startedAtMs === null ? 0 : now - startedAtMs;
};

interface MeetingHeaderProps {
  topics: MeetingTopic[];
  onTopicsChanged: () => void;
  onOpenSettings: () => void;
}

/**
 * The page's title and its recording controls: "New recording" opens a
 * short form; while recording, a bar with the time and a stop button.
 */
export const MeetingHeader: React.FC<MeetingHeaderProps> = ({
  topics,
  onTopicsChanged,
  onOpenSettings,
}) => {
  const { t } = useTranslation();
  const { recording, started_at_ms, microphone_lost } = useMeetingState();
  const osType = useOsType();
  const elapsed = useElapsed(started_at_ms);
  const [composing, setComposing] = useState(false);
  const [pending, setPending] = useState<"starting" | "stopping" | null>(null);
  // The last meeting is being transcribed; shown until the next one starts.
  const [saved, setSaved] = useState(false);
  const [kind, setKind] = useState<MeetingKind>("online");
  const [topicId, setTopicId] = useState<number | null>(null);
  const [title, setTitle] = useState("");

  // Start the way the last meeting did, as the shortcut does.
  useEffect(() => {
    commands.getLastMeetingOptions().then((result) => {
      if (result.status !== "ok") return;
      setKind(result.data.kind);
      setTopicId(result.data.topic_id);
    });
  }, []);

  // A deleted topic is no longer offered.
  useEffect(() => {
    if (topicId !== null && !topics.some((topic) => topic.id === topicId)) {
      setTopicId(null);
    }
  }, [topics, topicId]);

  // Started elsewhere (shortcut, tray, a noticed call): the form is done.
  useEffect(() => {
    if (recording) setComposing(false);
  }, [recording]);

  const start = async () => {
    setSaved(false);
    setPending("starting");
    const options: MeetingStartOptions = {
      kind,
      topic_id: topicId,
      title,
      // Filled from the calendar event under way, if there is one.
      participants: "",
    };
    const result = await commands.startMeeting(options);
    setPending(null);
    if (result.status === "error") {
      notify({
        title: t("settings.meeting.startFailed", { error: result.error }),
      });
      return;
    }
    setComposing(false);
    setTitle("");
  };

  const stop = async () => {
    setPending("stopping");
    const result = await commands.stopMeeting();
    setPending(null);
    if (result.status === "error") {
      notify({
        title: t("settings.meeting.stopFailed", { error: result.error }),
      });
    } else {
      setSaved(true);
    }
  };

  return (
    <div className="space-y-3">
      <div className="flex items-center gap-2">
        <h1 className="flex-1 text-xl font-semibold">
          {t("settings.meeting.page.title")}
        </h1>
        <Button
          variant="ghost"
          size="sm"
          onClick={onOpenSettings}
          title={t("settings.meeting.page.settings")}
          aria-label={t("settings.meeting.page.settings")}
        >
          <Settings2 className="w-4 h-4" />
        </Button>
        {!recording && !composing && (
          <Button size="sm" onClick={() => setComposing(true)}>
            <span className="flex items-center gap-1.5">
              <Circle className="w-3 h-3 fill-current" />
              {t("settings.meeting.page.newRecording")}
            </span>
          </Button>
        )}
      </div>

      {recording && (
        <div
          className={`flex items-center gap-3 rounded-lg border px-4 py-2.5 ${
            microphone_lost
              ? "border-warning bg-warning-wash"
              : "border-error/40 bg-error-wash"
          }`}
          aria-live="polite"
        >
          <Circle className="w-3 h-3 shrink-0 fill-error text-error animate-pulse" />
          <span className="flex-1 text-sm font-medium">
            {microphone_lost
              ? t("settings.meeting.page.microphoneLost")
              : t("settings.meeting.recording")}
          </span>
          <span className="font-mono tabular-nums text-sm text-ink-2">
            {formatElapsed(elapsed)}
          </span>
          <Button
            variant="danger"
            size="sm"
            onClick={stop}
            disabled={pending !== null}
          >
            <span className="flex items-center gap-1.5">
              <Square className="w-3 h-3 fill-current" />
              {pending === "stopping"
                ? t("settings.meeting.stopping")
                : t("settings.meeting.stop")}
            </span>
          </Button>
        </div>
      )}

      {!recording && composing && (
        <div className="rounded-lg border border-line bg-background px-4 py-3 space-y-3">
          <KindPicker value={kind} onChange={setKind} />
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <Input
              value={title}
              onChange={(event) => setTitle(event.target.value)}
              placeholder={t("settings.meeting.titlePlaceholder")}
              aria-label={t("settings.meeting.fields.title")}
              autoFocus
            />
            <TopicSelect
              topics={topics}
              value={topicId}
              onChange={setTopicId}
              onCreated={onTopicsChanged}
            />
          </div>
          <p className="text-xs text-ink-3">
            {kind === "online"
              ? t("settings.meeting.kindOnlineHint")
              : t("settings.meeting.kindOnSiteHint")}
          </p>
          {osType === "macos" && (
            <p className="text-xs text-ink-3">
              {t("settings.meeting.page.lidHint")}
            </p>
          )}
          <div className="flex justify-end gap-2">
            <Button
              variant="ghost"
              size="sm"
              onClick={() => setComposing(false)}
              disabled={pending !== null}
            >
              {t("settings.meeting.page.cancel")}
            </Button>
            <Button size="sm" onClick={start} disabled={pending !== null}>
              {pending === "starting"
                ? t("settings.meeting.starting")
                : t("settings.meeting.start")}
            </Button>
          </div>
        </div>
      )}

      {!recording && !composing && saved && (
        <p className="text-sm text-ink-2" aria-live="polite">
          {t("settings.meeting.saved")}
        </p>
      )}
    </div>
  );
};
