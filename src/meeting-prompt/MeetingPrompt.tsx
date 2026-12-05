import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Circle, ShieldCheck } from "lucide-react";
import { commands, events, type MeetingPrompt as Prompt } from "@/bindings";

/** Asks whether to record the call Handy noticed. */
export const MeetingPrompt: React.FC = () => {
  const { t } = useTranslation();
  const [prompt, setPrompt] = useState<Prompt | null>(null);
  const [answering, setAnswering] = useState(false);

  useEffect(() => {
    commands.getMeetingPrompt().then(setPrompt);
    const unlisten = events.meetingPromptEvent.listen(({ payload }) => {
      setPrompt(payload.prompt);
      setAnswering(false);
    });
    return () => {
      unlisten.then((off) => off());
    };
  }, []);

  if (!prompt) return null;

  const answer = async (record: boolean) => {
    setAnswering(true);
    const result = await commands.answerMeetingPrompt(record);
    if (result.status === "error") {
      console.error("Failed to answer the meeting prompt:", result.error);
    }
    setAnswering(false);
  };

  return (
    <div className="h-screen w-screen p-1.5">
      <div className="h-full w-full rounded-xl border border-line-strong bg-background text-text shadow-lg px-4 py-3 flex flex-col justify-between">
        <div>
          <p className="flex items-center gap-2 text-sm font-semibold">
            <Circle className="w-3 h-3 fill-error text-error" />
            {t("meetingPrompt.title", { app: prompt.app_name })}
          </p>
          {prompt.event_title && (
            <p className="mt-0.5 truncate text-sm">{prompt.event_title}</p>
          )}
          <p className="mt-1 flex items-start gap-1.5 text-xs text-ink-2">
            <ShieldCheck className="w-3.5 h-3.5 mt-px shrink-0" />
            {t("meetingPrompt.consent")}
          </p>
        </div>
        <div className="flex justify-end gap-2">
          <button
            type="button"
            onClick={() => answer(false)}
            disabled={answering}
            className="px-3 py-1 text-sm rounded-lg border border-line bg-wash hover:bg-logo-primary/20 disabled:opacity-50"
          >
            {t("meetingPrompt.ignore")}
          </button>
          <button
            type="button"
            onClick={() => answer(true)}
            disabled={answering}
            className="px-3 py-1 text-sm font-medium rounded-lg border border-background-ui bg-background-ui text-white hover:bg-background-ui/80 disabled:opacity-50"
          >
            {t("meetingPrompt.record")}
          </button>
        </div>
      </div>
    </div>
  );
};
