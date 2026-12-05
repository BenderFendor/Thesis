import { useCallback, useMemo, useState } from "react";
import { z } from "zod";

import type { NewsArticle } from "@/lib/api";
import type { DeepReadonly } from "@/lib/deep-readonly";

const STORAGE_PREFIX = "feedPosition:";
const NO_ARTICLES: readonly NewsArticle[] = [];

const SavedPositionSchema = z.object({
  activeId: z.number().nullable(),
  orderIds: z.array(z.number()),
  seenIds: z.array(z.number()),
});

/**
 * Where the reader was in one feed: the stories reached so far, in order, the open one, and the
 * stories seen before the last refresh, which go to the end.
 */
type FeedPosition = z.infer<typeof SavedPositionSchema>;

const EMPTY_POSITION: FeedPosition = { activeId: null, orderIds: [], seenIds: [] };

const readSavedPosition = (key: string): FeedPosition => {
  try {
    const text = globalThis.sessionStorage.getItem(STORAGE_PREFIX + key);
    if (text === null) {
      return EMPTY_POSITION;
    }
    const parsed = SavedPositionSchema.safeParse(JSON.parse(text));
    if (parsed.success) {
      return parsed.data;
    }
    return EMPTY_POSITION;
  } catch {
    return EMPTY_POSITION;
  }
};

const writeSavedPosition = (key: string, position: DeepReadonly<FeedPosition>): void => {
  try {
    globalThis.sessionStorage.setItem(STORAGE_PREFIX + key, JSON.stringify(position));
  } catch {
    // Storage full or blocked: the feed still works, it only forgets the place on remount.
  }
};

/**
 * The feed order with the stories already reached kept in place: they stay first, in the order
 * the reader saw them, and the new ranking only orders the stories after them.
 * @param {readonly NewsArticle[]} reached The stories reached so far, in order.
 * @param {readonly NewsArticle[]} ranked The latest ranking.
 * @returns {readonly NewsArticle[]} The order to show.
 */
const keepReachedOrder = (
  reached: readonly NewsArticle[],
  ranked: readonly NewsArticle[],
): readonly NewsArticle[] => {
  if (reached.length === 0) {
    return ranked;
  }
  const reachedIds = new Set(reached.map((article) => article.id));
  return [...reached, ...ranked.filter((article) => !reachedIds.has(article.id))];
};

/**
 * The ranking with stories seen before the last refresh moved to the end, so a refresh opens on
 * stories the reader has not seen.
 * @param {readonly NewsArticle[]} ranked The latest ranking.
 * @param {readonly number[]} seenIds Stories seen before the last refresh.
 * @returns {readonly NewsArticle[]} The ranking, unseen stories first.
 */
const seenLast = (ranked: readonly NewsArticle[], seenIds: readonly number[]): readonly NewsArticle[] => {
  if (seenIds.length === 0) {
    return ranked;
  }
  const seen = new Set(seenIds);
  return [
    ...ranked.filter((article) => !seen.has(article.id)),
    ...ranked.filter((article) => seen.has(article.id)),
  ];
};

/**
 * The stories with the given ids, in that order, skipping ids no longer in the ranking.
 * @param {readonly number[]} ids Saved story ids.
 * @param {readonly NewsArticle[]} ranked The latest ranking.
 * @returns {readonly NewsArticle[]} The stories found.
 */
const articlesWithIds = (
  ids: readonly number[],
  ranked: readonly NewsArticle[],
): readonly NewsArticle[] => {
  const byId = new Map(ranked.map((article) => [article.id, article]));
  return ids.flatMap((id) => byId.get(id) ?? []);
};

interface StableFeedOrder {
  /** The stories to show. */
  readonly articles: readonly NewsArticle[];
  /** The story the reader was on when the feed last closed, to open it there again. */
  readonly restoredActiveId: number | null;
  /** Record that the reader reached the story at `index`. */
  readonly markReached: (index: number) => void;
  /** Start again from the top with the latest ranking, unseen stories first. */
  readonly reset: () => void;
}

/**
 * Keep the reader's place in the feed. A new ranking (after a refetch, a like or a favourite)
 * never moves a story the reader has reached, so the story on screen stays put; and the order
 * and current story are kept for the session, so the feed opens where it was after the app
 * switches tabs or Android recreates the page.
 * @param {readonly NewsArticle[]} ranked The latest ranking.
 * @param {string} positionKey Names this feed (its category), so each keeps its own place.
 * @returns {StableFeedOrder} The order to show and its controls.
 */
const useStableFeedOrder = (
  ranked: readonly NewsArticle[],
  positionKey: string,
): StableFeedOrder => {
  const [saved, setSaved] = useState(() => readSavedPosition(positionKey));
  const [reached, setReached] = useState<readonly NewsArticle[] | null>(null);
  // Until the reader moves, the saved order is resolved against each new ranking.
  const reachedNow = useMemo(
    () => reached ?? articlesWithIds(saved.orderIds, ranked),
    [ranked, reached, saved.orderIds],
  );
  const articles = useMemo(
    () => keepReachedOrder(reachedNow, seenLast(ranked, saved.seenIds)),
    [ranked, reachedNow, saved.seenIds],
  );
  const markReached = useCallback(
    (index: number): void => {
      const active = articles[index];
      if (active === undefined) {
        return;
      }
      const nextReached = articles.slice(0, Math.max(reachedNow.length, index + 1));
      writeSavedPosition(positionKey, {
        activeId: active.id,
        orderIds: nextReached.map((article) => article.id),
        seenIds: saved.seenIds,
      });
      if (nextReached.length > reachedNow.length || reached === null) {
        setReached(nextReached);
      }
    },
    [articles, positionKey, reached, reachedNow, saved.seenIds],
  );
  const reset = useCallback((): void => {
    const seenIds = [...new Set([...saved.seenIds, ...reachedNow.map((article) => article.id)])];
    const fresh = { ...EMPTY_POSITION, seenIds };
    writeSavedPosition(positionKey, fresh);
    setSaved(fresh);
    setReached(NO_ARTICLES);
  }, [positionKey, reachedNow, saved.seenIds]);
  return { articles, markReached, reset, restoredActiveId: saved.activeId };
};

export type { StableFeedOrder };
export { keepReachedOrder, seenLast, useStableFeedOrder };
