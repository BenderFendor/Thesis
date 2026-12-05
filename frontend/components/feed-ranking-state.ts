import { SCROLL_INITIAL_RENDER_COUNT, SCROLL_REVEAL_THRESHOLD } from "@/lib/feed-ranking";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { RefObject } from "react";
import type { NewsArticle } from "@/lib/api";
import { useStableFeedOrder } from "./feed-position";
import { useFeedImageLoader, useFeedIntersectionObserver } from "./feed-scroll";

interface FeedRankingState {
  readonly containerRef: RefObject<HTMLDivElement | null>;
  readonly effectiveActiveIndex: number;
  readonly effectiveVisibleArticles: readonly NewsArticle[];
  readonly ogImages: Record<number, string>;
  /** Make the first story the active one again and render only the first chunk. */
  readonly startOver: () => void;
}

interface FeedRankingStateOptions {
  readonly rankedArticles: readonly NewsArticle[];
  /** The story to open the feed on, when it remounts where the reader left it. */
  readonly initialActiveArticleId?: number | null;
}

/**
 * Scroll once to the story the feed opens on, before the intersection observer reports the
 * first story as the active one.
 * @param {Readonly<{ current: HTMLDivElement | null }>} containerRef The feed scroller.
 * @param {number} index The opening story's index.
 */
const useOpenOnStory = (
  containerRef: Readonly<{ current: HTMLDivElement | null }>,
  index: number,
): void => {
  const openedRef = useRef(false);
  useLayoutEffect(() => {
    const container = containerRef.current;
    // Only the first render with stories on screen; later the reader scrolls freely.
    if (openedRef.current || container === null) {
      return;
    }
    openedRef.current = true;
    const story = container.querySelector<HTMLElement>(`[data-index="${index}"]`);
    if (story !== null && index > 0) {
      container.scrollTop = story.offsetTop;
    }
  });
};

const getTargetActiveIndex = (
  activeArticleId: number | null,
  activeIndex: number,
  renderCount: number,
  rankedArticles: readonly NewsArticle[],
): number => {
  const visibleArticleId =
    rankedArticles.slice(0, Math.min(renderCount, rankedArticles.length))[activeIndex]?.id;
  const trackedArticleId =
    activeArticleId ?? visibleArticleId ?? rankedArticles[0]?.id ?? null;
  if (trackedArticleId === null) {
    return 0;
  }

  const nextIndex = rankedArticles.findIndex((article) => article.id === trackedArticleId);
  if (nextIndex === -1) {
    return Math.min(activeIndex, Math.max(0, rankedArticles.length - 1));
  }

  return nextIndex;
};

const getEffectiveActiveIndex = (targetActiveIndex: number, articleCount: number): number => {
  if (articleCount === 0) {
    return 0;
  }
  return Math.min(targetActiveIndex, Math.max(0, articleCount - 1));
};

const getEffectiveRenderCount = (
  renderCount: number,
  effectiveActiveIndex: number,
  articleCount: number,
): number => {
  if (articleCount === 0) {
    return 0;
  }

  const minimumForActive = effectiveActiveIndex + SCROLL_REVEAL_THRESHOLD + 1;
  return Math.min(
    Math.max(renderCount, SCROLL_INITIAL_RENDER_COUNT, minimumForActive),
    articleCount,
  );
};

const useFeedRankingWindow = ({ initialActiveArticleId = null, rankedArticles }: FeedRankingStateOptions) => {
  const [activeIndex, setActiveIndex] = useState(0);
  const [activeArticleId, setActiveArticleId] = useState<number | null>(initialActiveArticleId);
  const [renderCount, setRenderCount] = useState(SCROLL_INITIAL_RENDER_COUNT);
  const containerRef = useRef<HTMLDivElement | null>(null);
  const targetActiveIndex = useMemo(
    () => getTargetActiveIndex(activeArticleId, activeIndex, renderCount, rankedArticles),
    [activeArticleId, activeIndex, rankedArticles, renderCount],
  );
  const articleCount = rankedArticles.length;
  const effectiveActiveIndex = getEffectiveActiveIndex(targetActiveIndex, articleCount);
  const effectiveRenderCount = useMemo(
    () => getEffectiveRenderCount(renderCount, effectiveActiveIndex, articleCount),
    [articleCount, effectiveActiveIndex, renderCount],
  );
  const effectiveVisibleArticles = useMemo(
    () => rankedArticles.slice(0, effectiveRenderCount),
    [effectiveRenderCount, rankedArticles],
  );

  return {
    containerRef,
    effectiveActiveIndex,
    effectiveVisibleArticles,
    renderCount,
    setActiveArticleId,
    setActiveIndex,
    setRenderCount,
  };
};

const useFeedRankingState = ({
  initialActiveArticleId,
  rankedArticles,
}: FeedRankingStateOptions): FeedRankingState => {
  const rankingWindow = useFeedRankingWindow({ initialActiveArticleId, rankedArticles });
  useOpenOnStory(rankingWindow.containerRef, rankingWindow.effectiveActiveIndex);
  const { setActiveArticleId, setActiveIndex, setRenderCount } = rankingWindow;
  const startOver = useCallback((): void => {
    setActiveArticleId(null);
    setActiveIndex(0);
    setRenderCount(SCROLL_INITIAL_RENDER_COUNT);
  }, [setActiveArticleId, setActiveIndex, setRenderCount]);
  const ogImages = useFeedImageLoader({
    activeIndex: rankingWindow.effectiveActiveIndex,
    visibleArticles: rankingWindow.effectiveVisibleArticles,
  });

  useFeedIntersectionObserver({
    containerRef: rankingWindow.containerRef,
    rankedArticles,
    renderCount: rankingWindow.renderCount,
    setActiveArticleId: rankingWindow.setActiveArticleId,
    setActiveIndex: rankingWindow.setActiveIndex,
    setRenderCount: rankingWindow.setRenderCount,
    visibleCount: rankingWindow.effectiveVisibleArticles.length,
  });

  return {
    containerRef: rankingWindow.containerRef,
    effectiveActiveIndex: rankingWindow.effectiveActiveIndex,
    effectiveVisibleArticles: rankingWindow.effectiveVisibleArticles,
    ogImages,
    startOver,
  };
};

/**
 * The feed's ranking window over a stable order: stories the reader has reached keep their
 * place when the ranking changes, and the feed reopens on the story it was on.
 * @param {readonly NewsArticle[]} rankedArticles The latest ranking.
 * @param {string} positionKey Names this feed so it keeps its own place.
 * @returns {{ rankedArticles: readonly NewsArticle[]; ranking: FeedRankingState; resetOrder: () => void }}
 *   The shown order, the ranking window and the order reset for a refresh.
 */
const usePlacedFeedRanking = (rankedArticles: readonly NewsArticle[], positionKey: string) => {
  const order = useStableFeedOrder(rankedArticles, positionKey);
  const ranking = useFeedRankingState({
    initialActiveArticleId: order.restoredActiveId,
    rankedArticles: order.articles,
  });
  const { markReached, reset } = order;
  const { startOver } = ranking;
  useEffect(() => {
    markReached(ranking.effectiveActiveIndex);
  }, [markReached, ranking.effectiveActiveIndex]);
  // A refresh moves the stories already seen, the active one included, to the end: the feed
  // starts over on the first story instead of following the old one down the list.
  const resetOrder = useCallback((): void => {
    reset();
    startOver();
  }, [reset, startOver]);
  return { rankedArticles: order.articles, ranking, resetOrder };
};

export { usePlacedFeedRanking };
