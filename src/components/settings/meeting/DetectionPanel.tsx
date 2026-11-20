import React, { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type DetectionSettings } from "@/bindings";
import { notify } from "@/stores/noticeStore";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { ToggleSwitch } from "../../ui/ToggleSwitch";

/** Whether Handy notices calls, and stops their meetings by itself. */
export const DetectionPanel: React.FC = () => {
  const { t } = useTranslation();
  const [settings, setSettings] = useState<DetectionSettings | null>(null);

  const load = useCallback(async () => {
    const result = await commands.getDetectionSettings();
    if (result.status === "ok") setSettings(result.data);
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  const save = async (
    change: () => ReturnType<typeof commands.setDetectMeetings>,
  ) => {
    const result = await change();
    if (result.status === "error") {
      notify({
        title: t("settings.meeting.detection.saveFailed", {
          error: result.error,
        }),
      });
    }
    load();
  };

  return (
    <SettingsGroup
      title={t("settings.meeting.detection.title")}
      description={t("settings.meeting.detection.description")}
    >
      <ToggleSwitch
        checked={settings?.enabled ?? true}
        onChange={(enabled) => save(() => commands.setDetectMeetings(enabled))}
        disabled={settings === null}
        label={t("settings.meeting.detection.enabled")}
        description={t("settings.meeting.detection.enabledDescription")}
        descriptionMode="inline"
        grouped={true}
      />
      <ToggleSwitch
        checked={settings?.auto_stop ?? true}
        onChange={(enabled) =>
          save(() => commands.setAutoStopMeetings(enabled))
        }
        disabled={settings === null || !settings.enabled}
        label={t("settings.meeting.detection.autoStop")}
        description={t("settings.meeting.detection.autoStopDescription")}
        descriptionMode="inline"
        grouped={true}
      />
    </SettingsGroup>
  );
};
