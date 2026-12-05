import { describe, expect, it } from "@jest/globals";
import { act, renderHook } from "@testing-library/react";

import { keepReachedOrder, seenLast, useStableFeedOrder } from "@/components/feed-position";
import { usePlacedFeedRanking } from "@/components/feed-ranking-state";
import { SCROLL_INITIAL_RENDER_COUNT } from "@/lib/feed-ranking";
import type { NewsArticle } from "@/lib/api";

const story = (id: number): NewsArticle => ({
  bias: "center",
  category: "politics",
  country: "US",
  credibility: "high",
  id,
  image: "https://images.example.com/story.jpg",
  originalLanguage: "en",
  publishedAt: "2026-12-05T12:00:00.000Z",
  source: "Wire",
  sourceId: "wire",
  summary: "",
  tags: [],
  title: `Story ${id}`,
  translated: false,
  url: `https://example.com/${id}`,
});

const stories = (storyIds: readonly number[]): readonly NewsArticle[] =>
  storyIds.map((id) => story(id));

const ids = (articles: readonly NewsArticle[]): readonly number[] => articles.map((article) => article.id);

describe("feed position", () => {
  it("keeps stories already reached in place when the ranking changes", () => {
    const order = keepReachedOrder(stories([1, 2]), stories([5, 1, 4, 2, 3]));
    expect(ids(order)).toStrictEqual([1, 2, 5, 4, 3]);
  });

  it("moves stories seen before a refresh to the end", () => {
    const order = seenLast(stories([1, 2, 3, 4]), [1, 3]);
    expect(ids(order)).toStrictEqual([2, 4, 1, 3]);
  });

  it("reopens on the same story after the feed remounts", () => {
    globalThis.sessionStorage.clear();
    const first = renderHook(() => useStableFeedOrder(stories([1, 2, 3, 4]), "all"));
    act(() => {
      first.result.current.markReached(2);
    });
    first.unmount();

    const reranked = stories([4, 3, 2, 1]);
    const second = renderHook(() => useStableFeedOrder(reranked, "all"));
    expect(second.result.current.restoredActiveId).toBe(3);
    expect(ids(second.result.current.articles)).toStrictEqual([1, 2, 3, 4]);
  });

  it("starts from unseen stories after a refresh", () => {
    globalThis.sessionStorage.clear();
    const ranked = stories([1, 2, 3, 4]);
    const { result } = renderHook(() => useStableFeedOrder(ranked, "all"));
    act(() => {
      result.current.markReached(1);
    });
    act(() => {
      result.current.reset();
    });
    expect(ids(result.current.articles)).toStrictEqual([3, 4, 1, 2]);
    expect(result.current.restoredActiveId).toBeNull();
  });

  it("starts a refresh on the first story, not the old one moved to the end", () => {
    const ranked = stories(Array.from({ length: 300 }, (_unused, index) => index + 1));
    const orderIds = ids(ranked.slice(0, 150));
    const saved = JSON.stringify({ activeId: 150, orderIds, seenIds: [] });
    globalThis.sessionStorage.setItem("feedPosition:deep", saved);
    const { result } = renderHook(() => usePlacedFeedRanking(ranked, "deep"));
    expect(result.current.ranking.effectiveActiveIndex).toBe(149);

    act(() => {
      result.current.resetOrder();
    });

    expect(result.current.ranking.effectiveActiveIndex).toBe(0);
    expect(result.current.ranking.effectiveVisibleArticles).toHaveLength(SCROLL_INITIAL_RENDER_COUNT);
    expect(result.current.rankedArticles[0]?.id).toBe(151);
  });
});
