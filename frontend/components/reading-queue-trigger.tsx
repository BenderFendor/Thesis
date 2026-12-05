"use client";

import { useCallback, useEffect, useState } from "react";
import type { ReactElement } from "react";
import { List } from "lucide-react";

import { Button } from "@/components/ui/button";

/** Window event that asks the reading queue sheet to open, from anywhere in the app. */
const OPEN_READING_QUEUE_EVENT = "scoop:open-reading-queue";
const ZERO = 0;

/** Open the reading queue sheet. The phone's More sheet uses this; it has no floating button. */
const openReadingQueue = (): void => {
  globalThis.dispatchEvent(new Event(OPEN_READING_QUEUE_EVENT));
};

/**
 * Open state for the reading queue sheet, opened by its button or by `openReadingQueue`.
 * @returns {Readonly<{ open: boolean; setOpen: (open: boolean) => void; show: () => void }>}
 *   The state, its setter for the sheet and a handler that opens it.
 */
const useReadingQueueOpen = () => {
  const [open, setOpen] = useState(false);
  const show = useCallback(() => {
    setOpen(true);
  }, []);
  useEffect(() => {
    globalThis.addEventListener(OPEN_READING_QUEUE_EVENT, show);
    return () => {
      globalThis.removeEventListener(OPEN_READING_QUEUE_EVENT, show);
    };
  }, [show]);
  return { open, setOpen, show };
};

interface QueueTriggerButtonProps {
  readonly expanded: boolean;
  readonly isLoaded: boolean;
  readonly onClick: () => void;
  readonly queuedArticleCount: number;
}

const QueueCount = ({ count }: Readonly<{ count: number }>) => (
  <span className="absolute -top-1 -right-1 flex h-5 w-5 items-center justify-center rounded-full bg-red-500 text-xs text-white font-semibold">
    {count}
  </span>
);

/**
 * The floating reading queue button, from the md breakpoint up. Phones open the queue from
 * the More sheet, so the button never covers the Feed's actions or the tab bar.
 * @param {Readonly<QueueTriggerButtonProps>} props Open state, load state, count and handler.
 * @returns {ReactElement} The button with its queued-article count.
 */
const QueueTriggerButton = ({
  expanded,
  isLoaded,
  onClick,
  queuedArticleCount,
}: Readonly<QueueTriggerButtonProps>): ReactElement => (
  <Button
    aria-expanded={expanded}
    aria-haspopup="dialog"
    aria-label="Open reading queue"
    className="fixed bottom-[var(--floating-bottom)] right-4 z-50 h-12 w-12 rounded-full bg-primary text-primary-foreground shadow-lg transition-shadow hover:shadow-xl max-md:hidden"
    onClick={onClick}
    size="icon"
    type="button"
    variant="outline"
  >
    <List className="h-6 w-6 text-primary-foreground" />
    {isLoaded && queuedArticleCount > ZERO && <QueueCount count={queuedArticleCount} />}
  </Button>
);

export { openReadingQueue, QueueTriggerButton, useReadingQueueOpen };
