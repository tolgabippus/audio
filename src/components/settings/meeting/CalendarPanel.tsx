import React, { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type CalendarStatus } from "@/bindings";
import { notify } from "@/stores/noticeStore";
import { Button } from "../../ui/Button";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { ToggleSwitch } from "../../ui/ToggleSwitch";

/** Whether and which of the Mac's calendars name meetings. */
export const CalendarPanel: React.FC = () => {
  const { t } = useTranslation();
  const [status, setStatus] = useState<CalendarStatus | null>(null);

  const load = useCallback(async () => {
    const result = await commands.getCalendarStatus();
    if (result.status === "ok") setStatus(result.data);
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  const failed = (error: string) =>
    notify({ title: t("settings.meeting.calendar.saveFailed", { error }) });

  const connect = async () => {
    const result = await commands.connectCalendar();
    if (result.status === "error") failed(result.error);
    else setStatus(result.data);
  };

  const setEnabled = async (enabled: boolean) => {
    const result = await commands.setCalendarEnabled(enabled);
    if (result.status === "error") failed(result.error);
    load();
  };

  const setShown = async (id: string, shown: boolean) => {
    const result = await commands.setCalendarShown(id, shown);
    if (result.status === "error") failed(result.error);
    load();
  };

  const granted = status?.access === "granted";

  return (
    <SettingsGroup
      title={t("settings.meeting.calendar.title")}
      description={t("settings.meeting.calendar.description")}
    >
      {status && !granted && (
        <div className="px-4 py-3 flex items-center gap-3">
          <p className="flex-1 text-sm text-ink-2">
            {status.access === "denied"
              ? t("settings.meeting.calendar.denied")
              : t("settings.meeting.calendar.connectDescription")}
          </p>
          {status.access === "not_determined" && (
            <Button variant="secondary" size="sm" onClick={connect}>
              {t("settings.meeting.calendar.connect")}
            </Button>
          )}
        </div>
      )}
      {granted && (
        <>
          <ToggleSwitch
            checked={status.enabled}
            onChange={setEnabled}
            label={t("settings.meeting.calendar.enabled")}
            description={t("settings.meeting.calendar.enabledDescription")}
            descriptionMode="inline"
            grouped={true}
          />
          {status.enabled && (
            <div className="px-4 py-3 space-y-1">
              <p className="text-xs text-ink-3 pb-1">
                {t("settings.meeting.calendar.which")}
              </p>
              {status.calendars.map((calendar) => (
                <label
                  key={calendar.id}
                  className="flex items-center gap-2 py-1 text-sm cursor-pointer"
                >
                  <input
                    type="checkbox"
                    checked={calendar.shown}
                    onChange={(event) =>
                      setShown(calendar.id, event.target.checked)
                    }
                    className="accent-logo-primary"
                  />
                  <span className="truncate">{calendar.title}</span>
                  <span className="truncate text-xs text-ink-3">
                    {calendar.source}
                  </span>
                </label>
              ))}
            </div>
          )}
        </>
      )}
    </SettingsGroup>
  );
};
