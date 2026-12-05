import { describe, expect, it, jest } from "@jest/globals";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

import { SourceGroupHeader } from "@/components/grid-view-source-header";
import type { NewsArticle } from "@/lib/api";

const ARTICLE: NewsArticle = {
  bias: "center",
  category: "general",
  country: "US",
  credibility: "high",
  id: 1,
  image: "none",
  originalLanguage: "en",
  publishedAt: "2026-04-23T12:00:00Z",
  source: "Example News",
  sourceId: "example-news",
  summary: "Summary",
  tags: [],
  title: "Test article",
  translated: false,
  url: "https://example.com/1",
};

const notFavorite = (): boolean => false;
const noop = (): void => {};

type HeaderGroup = Parameters<typeof SourceGroupHeader>[0]["group"];

const groupWith = (articleCount: number): HeaderGroup => ({
  articles: Array.from({ length: articleCount }, (_unused, index) => ({ ...ARTICLE, id: index + 1 })),
  sourceId: "example-news",
  sourceName: "Example News",
});
const THREE_STORIES = groupWith(3);
const TWO_STORIES = groupWith(2);

const renderHeader = (group: HeaderGroup, onToggleExpand: () => void = noop): void => {
  render(
    <SourceGroupHeader
      group={group}
      isExpanded={false}
      isFavorite={notFavorite}
      onToggleExpand={onToggleExpand}
      onToggleFavorite={noop}
    />,
  );
};

describe("phone source shelf toggle", () => {
  it("opens the shelf into a grid when the source has more stories than fit", async () => {
    const onToggleExpand = jest.fn<() => void>();
    renderHeader(THREE_STORIES, onToggleExpand);
    const toggle = screen.getByRole("button", { name: "See all" });
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    await userEvent.setup().click(toggle);
    expect(onToggleExpand).toHaveBeenCalledTimes(1);
  });

  it("is absent when the shelf already shows every story", () => {
    renderHeader(TWO_STORIES);
    expect(screen.queryByRole("button", { name: "See all" })).toBeNull();
  });
});
