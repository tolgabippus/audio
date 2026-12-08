import React from "react";
import { useTranslation } from "react-i18next";
import {
  ArrowLeft,
  Headphones,
  Laptop,
  ShieldCheck,
  Volume2,
} from "lucide-react";
import type { Meeting, MeetingTopic } from "@/bindings";
import { useOsType } from "@/hooks/useOsType";
import { Button } from "../../ui/Button";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { ShortcutInput } from "../ShortcutInput";
import { CalendarPanel } from "./CalendarPanel";
import { DetectionPanel } from "./DetectionPanel";
import { ExportPanel } from "./ExportPanel";
import { SummaryPanel } from "./SummaryPanel";
import { TopicsPanel } from "./TopicsPanel";

interface MeetingOptionsProps {
  meetings: Meeting[];
  topics: MeetingTopic[];
  exportDir: string | null;
  onExportDirChanged: (dir: string | null) => void;
  onTopicsChanged: () => void;
  onBack: () => void;
}

/** Everything about meetings that is set once, apart from the meetings. */
export const MeetingOptions: React.FC<MeetingOptionsProps> = ({
  meetings,
  topics,
  exportDir,
  onExportDirChanged,
  onTopicsChanged,
  onBack,
}) => {
  const { t } = useTranslation();
  const osType = useOsType();

  const tips = [
    { icon: ShieldCheck, text: t("settings.meeting.consent") },
    { icon: Headphones, text: t("settings.meeting.headphones") },
    ...(osType === "macos"
      ? [{ icon: Laptop, text: t("settings.meeting.page.lidHint") }]
      : []),
    ...(osType === "macos"
      ? [{ icon: Volume2, text: t("settings.meeting.permission") }]
      : []),
  ];

  return (
    <div className="space-y-6">
      <div className="flex items-center gap-2">
        <Button variant="ghost" size="sm" onClick={onBack}>
          <span className="flex items-center gap-1">
            <ArrowLeft className="w-4 h-4" />
            {t("settings.meeting.detail.back")}
          </span>
        </Button>
      </div>
      <h1 className="px-4 text-xl font-semibold">
        {t("settings.meeting.page.settings")}
      </h1>
      <SettingsGroup
        title={t("settings.meeting.title")}
        description={t("settings.meeting.description")}
      >
        <ShortcutInput shortcutId="meeting_toggle" grouped={true} />
        {tips.map(({ icon: Icon, text }) => (
          <div key={text} className="px-4 py-3 flex items-start gap-3 text-sm">
            <Icon className="w-4 h-4 mt-0.5 shrink-0 text-ink-2" />
            <p className="text-ink-2">{text}</p>
          </div>
        ))}
      </SettingsGroup>
      <TopicsPanel
        topics={topics}
        meetings={meetings}
        onChanged={onTopicsChanged}
      />
      {osType === "macos" && <CalendarPanel />}
      {osType === "macos" && <DetectionPanel />}
      <SummaryPanel />
      <ExportPanel dir={exportDir} onChanged={onExportDirChanged} />
    </div>
  );
};
