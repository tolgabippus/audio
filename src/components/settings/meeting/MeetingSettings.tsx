import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import { useOsType } from "@/hooks/useOsType";
import { MeetingDetail } from "./MeetingDetail";
import { MeetingHeader } from "./MeetingHeader";
import { MeetingOptions } from "./MeetingOptions";
import { MeetingTable } from "./MeetingTable";
import { UpcomingEvents } from "./UpcomingEvents";
import { useMeetings } from "./useMeetings";

/** The folder meetings are exported to, as the backend has it. */
const useExportDir = () => {
  const [dir, setDir] = useState<string | null>(null);
  useEffect(() => {
    commands.getMeetingExportDir().then((result) => {
      if (result.status === "ok") setDir(result.data);
    });
  }, []);
  return [dir, setDir] as const;
};

type View =
  | { name: "list" }
  | { name: "settings" }
  | { name: "meeting"; id: string };

/** The Meeting page: the meetings, one meeting, or their settings. */
export const MeetingSettings: React.FC = () => {
  const { t } = useTranslation();
  const osType = useOsType();
  const {
    meetings,
    topics,
    summarizing,
    summaryErrors,
    loading,
    error,
    reload,
  } = useMeetings();
  const [exportDir, setExportDir] = useExportDir();
  const [view, setView] = useState<View>({ name: "list" });
  const toList = () => setView({ name: "list" });

  const open =
    view.name === "meeting"
      ? meetings.find((m) => m.id === view.id)
      : undefined;

  // A meeting deleted elsewhere closes.
  useEffect(() => {
    if (view.name === "meeting" && !loading && !open) toList();
  }, [view, open, loading]);

  if (open) {
    return (
      <div className="max-w-3xl w-full mx-auto">
        <MeetingDetail
          meeting={open}
          topics={topics}
          canExport={exportDir !== null}
          summarizing={summarizing.has(open.id)}
          summaryError={summaryErrors[open.id]}
          onBack={toList}
          onChanged={reload}
        />
      </div>
    );
  }

  if (view.name === "settings") {
    return (
      <div className="max-w-3xl w-full mx-auto">
        <MeetingOptions
          meetings={meetings}
          topics={topics}
          exportDir={exportDir}
          onExportDirChanged={setExportDir}
          onTopicsChanged={reload}
          onBack={toList}
        />
      </div>
    );
  }

  return (
    <div className="max-w-4xl w-full mx-auto space-y-6">
      <MeetingHeader
        topics={topics}
        onTopicsChanged={reload}
        onOpenSettings={() => setView({ name: "settings" })}
      />
      {osType === "macos" && (
        <UpcomingEvents onOpenSettings={() => setView({ name: "settings" })} />
      )}
      {error && (
        <p className="text-sm text-error">
          {t("settings.meeting.list.loadFailed", { error })}
        </p>
      )}
      <MeetingTable
        meetings={meetings}
        topics={topics}
        loading={loading}
        onOpen={(id) => setView({ name: "meeting", id })}
        summarizing={summarizing}
      />
    </div>
  );
};
