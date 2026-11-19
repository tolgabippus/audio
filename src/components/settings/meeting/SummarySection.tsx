import React from "react";
import { useTranslation } from "react-i18next";
import { Sparkles } from "lucide-react";
import { commands, type Meeting } from "@/bindings";
import { MarkdownContent } from "@/components/whats-new/MarkdownContent";
import { Button } from "../../ui/Button";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { checkboxesForDisplay } from "./meetings";

interface SummarySectionProps {
  meeting: Meeting;
  running: boolean;
  /** Why the last summary failed, if it did. */
  error?: string;
  /** Transcription is still under way. */
  transcribing: boolean;
}

/** The meeting's AI summary, and the button that makes it. */
export const SummarySection: React.FC<SummarySectionProps> = ({
  meeting,
  running,
  error,
  transcribing,
}) => {
  const { t } = useTranslation();
  const hasSummary = meeting.summary.trim() !== "";
  const canSummarize =
    !running && !transcribing && meeting.transcript.trim() !== "";

  let body: React.ReactNode;
  if (running) {
    body = (
      <p className="text-sm text-ink-2 animate-pulse">
        {t("settings.meeting.summary.running")}
      </p>
    );
  } else if (hasSummary) {
    body = (
      <div className="text-sm select-text">
        <MarkdownContent markdown={checkboxesForDisplay(meeting.summary)} />
      </div>
    );
  } else {
    body = (
      <p className="text-sm text-ink-2">{t("settings.meeting.summary.none")}</p>
    );
  }

  return (
    <SettingsGroup title={t("settings.meeting.summary.title")}>
      <div className="px-4 py-3 space-y-3">
        {body}
        {error && !running && (
          <p className="text-xs text-error whitespace-pre-wrap">
            {t("settings.meeting.summary.failed", { error })}
          </p>
        )}
        <Button
          variant="secondary"
          size="sm"
          onClick={() => commands.summarizeMeeting(meeting.id)}
          disabled={!canSummarize}
        >
          <span className="flex items-center gap-1">
            <Sparkles className="w-4 h-4" />
            {hasSummary
              ? t("settings.meeting.summary.again")
              : t("settings.meeting.summary.make")}
          </span>
        </Button>
      </div>
    </SettingsGroup>
  );
};
