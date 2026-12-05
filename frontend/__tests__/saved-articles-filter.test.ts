import { describe, expect, it } from "@jest/globals";
import type { NewsArticle } from "@/lib/api";
import { filterSavedArticles, mergeSavedArticles } from "@/app/saved/saved-workspace-model";

const article = (id: number, title: string, source: string, summary = ""): NewsArticle => ({
  bias: "center",
  category: "general",
  country: "US",
  credibility: "high",
  id,
  image: "/placeholder.svg",
  originalLanguage: "en",
  publishedAt: "2026-10-21T00:00:00.000Z",
  source,
  sourceId: source.toLowerCase(),
  summary,
  tags: [],
  title,
  translated: false,
  url: `https://news.test/${id}`,
});

const bookmarked = [article(1, "Harbour reopens", "Post-Courier"), article(2, "Rates hold", "CNA")];
const liked = [article(2, "Rates hold", "CNA"), article(3, "Whales return", "ABC", "Beaches shut")];
const saved = mergeSavedArticles(bookmarked, liked);

const ids = (filter: Parameters<typeof filterSavedArticles>[1], query = ""): number[] =>
  filterSavedArticles(saved, filter, query).map((entry) => entry.id);

describe("saved article filter", () => {
  it("keeps an article saved both ways under either filter", () => {
    expect.hasAssertions();
    expect(ids("all")).toStrictEqual([1, 2, 3]);
    expect(ids("bookmark")).toStrictEqual([1, 2]);
    expect(ids("liked")).toStrictEqual([2, 3]);
  });

  it("searches title, source and summary, ignoring case and outer spaces", () => {
    expect.hasAssertions();
    expect(ids("all", "  HARBOUR ")).toStrictEqual([1]);
    expect(ids("all", "cna")).toStrictEqual([2]);
    expect(ids("liked", "beaches")).toStrictEqual([3]);
    expect(ids("bookmark", "beaches")).toStrictEqual([]);
  });
});
