import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { open } from "@tauri-apps/plugin-dialog";
import { FolderOpen } from "lucide-react";
import { commands, type MeetingTopic } from "@/bindings";
import { notify } from "@/stores/noticeStore";
import { Button } from "../../ui/Button";
import { Textarea } from "../../ui/Textarea";

interface TopicContextProps {
  topic: MeetingTopic;
  onSaved: () => void;
  onClose: () => void;
}

/** What the summary reads about a topic: a folder and a few lines. */
export const TopicContext: React.FC<TopicContextProps> = ({
  topic,
  onSaved,
  onClose,
}) => {
  const { t } = useTranslation();
  const [dir, setDir] = useState<string | null>(topic.context_dir);
  const [notes, setNotes] = useState(topic.context_notes);
  const [saving, setSaving] = useState(false);

  const choose = async () => {
    try {
      const picked = await open({
        directory: true,
        multiple: false,
        defaultPath: dir ?? undefined,
        title: t("settings.meeting.topics.context.choose"),
      });
      if (typeof picked === "string") setDir(picked);
    } catch (error) {
      console.error("Failed to pick the topic's folder:", error);
    }
  };

  const useExportFolder = async () => {
    const result = await commands.getMeetingTopicExportFolder(topic.id);
    if (result.status === "error") {
      notify({
        title: t("settings.meeting.topics.context.saveFailed", {
          error: result.error,
        }),
      });
      return;
    }
    if (result.data === null) {
      notify({ title: t("settings.meeting.topics.context.noExportFolder") });
      return;
    }
    setDir(result.data);
  };

  const save = async () => {
    setSaving(true);
    const result = await commands.setMeetingTopicContext(topic.id, dir, notes);
    setSaving(false);
    if (result.status === "error") {
      notify({
        title: t("settings.meeting.topics.context.saveFailed", {
          error: result.error,
        }),
      });
      return;
    }
    onSaved();
    onClose();
  };

  return (
    <div className="px-4 pb-3 space-y-3">
      <p className="text-xs text-ink-3">
        {t("settings.meeting.topics.context.description")}
      </p>
      <div className="space-y-1">
        <span className="text-xs text-ink-3">
          {t("settings.meeting.topics.context.folder")}
        </span>
        <div className="flex items-center gap-2">
          <FolderOpen className="w-4 h-4 shrink-0 text-ink-3" />
          <p
            className={`flex-1 min-w-0 truncate text-sm ${dir ? "font-mono" : "text-ink-2"}`}
            title={dir ?? undefined}
          >
            {dir ?? t("settings.meeting.topics.context.noFolder")}
          </p>
          {dir && (
            <Button variant="ghost" size="sm" onClick={() => setDir(null)}>
              {t("settings.meeting.topics.context.removeFolder")}
            </Button>
          )}
        </div>
        <div className="flex flex-wrap gap-2">
          <Button variant="secondary" size="sm" onClick={choose}>
            {t("settings.meeting.topics.context.choose")}
          </Button>
          <Button variant="secondary" size="sm" onClick={useExportFolder}>
            {t("settings.meeting.topics.context.useExportFolder")}
          </Button>
        </div>
      </div>
      <label className="block space-y-1">
        <span className="text-xs text-ink-3">
          {t("settings.meeting.topics.context.notes")}
        </span>
        <Textarea
          value={notes}
          onChange={(event) => setNotes(event.target.value)}
          placeholder={t("settings.meeting.topics.context.notesPlaceholder")}
          className="w-full"
        />
      </label>
      <p className="text-xs text-ink-3">
        {t("settings.meeting.topics.context.privacy")}
      </p>
      <div className="flex justify-end gap-2">
        <Button variant="ghost" size="sm" onClick={onClose} disabled={saving}>
          {t("settings.meeting.topics.cancel")}
        </Button>
        <Button variant="primary" size="sm" onClick={save} disabled={saving}>
          {t("settings.meeting.topics.save")}
        </Button>
      </div>
    </div>
  );
};
