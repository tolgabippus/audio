import React, { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { open } from "@tauri-apps/plugin-dialog";
import { CheckCircle2, CircleAlert } from "lucide-react";
import { commands, type SummaryModel, type SummarySettings } from "@/bindings";
import { notify } from "@/stores/noticeStore";
import { Button } from "../../ui/Button";
import { Select } from "../../ui/Select";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { ToggleSwitch } from "../../ui/ToggleSwitch";

type Check =
  | { state: "idle" }
  | { state: "checking" }
  | { state: "ok" }
  | { state: "failed"; error: string };

/** Whether and with which Claude Code meetings are summarised. */
export const SummaryPanel: React.FC = () => {
  const { t } = useTranslation();
  const [settings, setSettings] = useState<SummarySettings | null>(null);
  const [check, setCheck] = useState<Check>({ state: "idle" });

  const load = useCallback(async () => {
    const result = await commands.getSummarySettings();
    if (result.status === "ok") setSettings(result.data);
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  const setAuto = async (enabled: boolean) => {
    const result = await commands.setAutoSummary(enabled);
    if (result.status === "error") {
      notify({
        title: t("settings.meeting.summary.saveFailed", {
          error: result.error,
        }),
      });
      return;
    }
    load();
  };

  const setPath = async (path: string | null) => {
    const result = await commands.setClaudePath(path);
    if (result.status === "error") {
      notify({
        title: t("settings.meeting.summary.saveFailed", {
          error: result.error,
        }),
      });
      return;
    }
    setCheck({ state: "idle" });
    load();
  };

  const setModel = async (model: SummaryModel) => {
    const result = await commands.setSummaryModel(model);
    if (result.status === "error") {
      notify({
        title: t("settings.meeting.summary.saveFailed", {
          error: result.error,
        }),
      });
      return;
    }
    setCheck({ state: "idle" });
    load();
  };

  const models: { value: SummaryModel; label: string }[] = [
    { value: "sonnet", label: t("settings.meeting.summary.models.sonnet") },
    { value: "haiku", label: t("settings.meeting.summary.models.haiku") },
    { value: "opus", label: t("settings.meeting.summary.models.opus") },
  ];

  const choose = async () => {
    try {
      const picked = await open({
        multiple: false,
        directory: false,
        title: t("settings.meeting.summary.choose"),
      });
      if (typeof picked === "string") await setPath(picked);
    } catch (error) {
      console.error("Failed to pick Claude Code:", error);
    }
  };

  const runCheck = async () => {
    setCheck({ state: "checking" });
    const result = await commands.checkClaude();
    setCheck(
      result.status === "ok"
        ? { state: "ok" }
        : { state: "failed", error: result.error },
    );
  };

  const found = settings?.found_path ?? null;

  return (
    <SettingsGroup
      title={t("settings.meeting.summary.settingsTitle")}
      description={t("settings.meeting.summary.settingsDescription")}
    >
      <ToggleSwitch
        checked={settings?.auto ?? true}
        onChange={setAuto}
        disabled={settings === null}
        label={t("settings.meeting.summary.auto")}
        description={t("settings.meeting.summary.autoDescription")}
        descriptionMode="inline"
        grouped={true}
      />
      <div className="px-4 py-3 flex items-center gap-3">
        <div className="flex-1 min-w-0">
          <p className="text-sm">{t("settings.meeting.summary.model")}</p>
          <p className="text-xs text-ink-3">
            {t("settings.meeting.summary.modelDescription")}
          </p>
        </div>
        <Select
          className="w-64 shrink-0"
          value={settings?.model ?? "sonnet"}
          options={models}
          isClearable={false}
          disabled={settings === null}
          onChange={(value) => {
            if (value) setModel(value as SummaryModel);
          }}
        />
      </div>
      <div className="px-4 py-3 space-y-2">
        <div className="flex items-center gap-3">
          <div className="flex-1 min-w-0">
            <p className="text-sm">{t("settings.meeting.summary.claude")}</p>
            <p
              className={`text-xs truncate ${found ? "font-mono text-ink-2" : "text-ink-3"}`}
              title={found ?? undefined}
            >
              {settings === null
                ? t("settings.meeting.summary.searching")
                : (found ?? t("settings.meeting.summary.notFound"))}
            </p>
          </div>
          <Button variant="secondary" size="sm" onClick={choose}>
            {t("settings.meeting.summary.choose")}
          </Button>
          {settings?.claude_path && (
            <Button variant="ghost" size="sm" onClick={() => setPath(null)}>
              {t("settings.meeting.summary.findAgain")}
            </Button>
          )}
          <Button
            variant="secondary"
            size="sm"
            onClick={runCheck}
            disabled={!found || check.state === "checking"}
          >
            {check.state === "checking"
              ? t("settings.meeting.summary.checking")
              : t("settings.meeting.summary.check")}
          </Button>
        </div>
        {check.state === "ok" && (
          <p className="flex items-center gap-1 text-xs text-moss">
            <CheckCircle2 className="w-4 h-4" />
            {t("settings.meeting.summary.checkOk")}
          </p>
        )}
        {check.state === "failed" && (
          <div className="flex items-start gap-1 text-xs text-error">
            <CircleAlert className="w-4 h-4 shrink-0" />
            <div>
              <p className="whitespace-pre-wrap">{check.error}</p>
              <p className="text-ink-2 mt-1">
                {t("settings.meeting.summary.checkHelp")}
              </p>
            </div>
          </div>
        )}
        <p className="text-xs text-ink-3">
          {t("settings.meeting.summary.privacy")}
        </p>
      </div>
    </SettingsGroup>
  );
};
