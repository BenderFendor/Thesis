import { useEffect } from "react";
import type { ReviewDecision } from "@/lib/api";

type ReviewStatus = ReviewDecision["status"];

const DECISION_SHORTCUTS = [
  { key: "a", status: "accepted" },
  { key: "r", status: "rejected" },
  { key: "u", status: "unsure" },
] as const satisfies readonly Readonly<{ key: string; status: ReviewStatus }>[];

type ReviewKeyEvent = Readonly<Pick<KeyboardEvent,
  "altKey" | "ctrlKey" | "metaKey" | "key" | "target" | "preventDefault">>;

const shortcutKey = (event: ReviewKeyEvent): string | null => {
  if (event.altKey || event.ctrlKey || event.metaKey || event.key.length !== 1 || isTextEntryTarget(event.target)) {
    return null;
  }
  return event.key.toLowerCase();
};

const isTextEntryTarget = (target: EventTarget | null): boolean =>
  target instanceof HTMLElement && (target.isContentEditable || target.matches("input, textarea, select"));

type ReviewKeyboardActions = Readonly<{
  currentItemKind: string | undefined;
  loadNext: () => Promise<void>;
  recordDecision: (status: ReviewStatus) => void;
  setEvidenceOpen: (open: boolean) => void;
}>;

const handleReviewQueueKeyboardShortcut = (
  event: ReviewKeyEvent,
  currentItemKind: string | undefined,
  loadNext: () => Promise<void>,
  recordDecision: (status: ReviewStatus) => void,
  setEvidenceOpen: (open: boolean) => void,
) => {
  const key = shortcutKey(event);
  if (key === null) {
    return;
  }
  const status = DECISION_SHORTCUTS.find((shortcut) => shortcut.key === key)?.status;
  if (status !== undefined) {
    event.preventDefault();
    recordDecision(status);
    return;
  }
  if (key === "n") {
    event.preventDefault();
    void loadNext();
    return;
  }
  if (key === "s" && currentItemKind === "claim") {
    event.preventDefault();
    setEvidenceOpen(true);
  }
};

const useReviewQueueKeyboard = (props: ReviewKeyboardActions) => {
  useEffect(() => {
    const handleKeyDown = (event: ReviewKeyEvent) => {
      handleReviewQueueKeyboardShortcut(
        event,
        props.currentItemKind,
        props.loadNext,
        props.recordDecision,
        props.setEvidenceOpen,
      );
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [props.currentItemKind, props.loadNext, props.recordDecision, props.setEvidenceOpen]);
};

export { useReviewQueueKeyboard };
