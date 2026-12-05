import { API_BASE_URL } from "@/lib/api";

import type { NewsArticle } from "@/lib/api";
import { z } from "zod";

const QueueDigestResponseSchema = z
    .object({
      content: z.string().optional(),
      digest: z.string().optional(),
    })
    .passthrough(),
  STRUCTURED_ARTICLE_BLOCK = /```json:articles\n[\s\S]*?\n```/gu,
  UNCATEGORIZED_LABEL = "Uncategorized";

type SavedArticleKind = "bookmark" | "liked" | "both";
/** Which saved articles the Articles section lists. */
type SavedFilter = "all" | "bookmark" | "liked";

interface SavedArticle extends NewsArticle {
  readonly type: SavedArticleKind;
}

interface QueueArticleSummary {
  readonly category: string;
  readonly source: string;
  readonly summary: string;
  readonly title: string;
  readonly url: string;
}

const normalizedCategory = (category: string): string => {
  const trimmedCategory = category.trim();
  if (trimmedCategory.length === 0) {
    return UNCATEGORIZED_LABEL;
  }
  return trimmedCategory;
};

const toQueueArticleSummary = (article: Readonly<NewsArticle>): QueueArticleSummary => ({
  category: normalizedCategory(article.category),
  source: article.source,
  summary: article.summary,
  title: article.title,
  url: article.url,
});

const groupArticleSummaries = (
  summaries: readonly QueueArticleSummary[],
): Record<string, QueueArticleSummary[]> => {
  const grouped = new Map<string, QueueArticleSummary[]>();
  for (const summary of summaries) {
    const existing = grouped.get(summary.category) ?? [];
    existing.push(summary);
    grouped.set(summary.category, existing);
  }
  return Object.fromEntries(grouped);
};

const mergeSavedArticles = (
  bookmarks: readonly NewsArticle[],
  likedArticles: readonly NewsArticle[],
): readonly SavedArticle[] => {
  const articlesByUrl = new Map<string, SavedArticle>();
  for (const article of bookmarks) {
    articlesByUrl.set(article.url, { ...article, type: "bookmark" });
  }
  for (const article of likedArticles) {
    const existing = articlesByUrl.get(article.url);
    if (existing === undefined) {
      articlesByUrl.set(article.url, { ...article, type: "liked" });
    } else {
      articlesByUrl.set(article.url, { ...existing, type: "both" });
    }
  }
  return [...articlesByUrl.values()];
};

const matchesSavedFilter = (article: Readonly<SavedArticle>, filter: SavedFilter): boolean =>
  filter === "all" || article.type === filter || article.type === "both";

const matchesSavedQuery = (article: Readonly<SavedArticle>, query: string): boolean =>
  query.length === 0 ||
  [article.title, article.source, article.summary].some((text) =>
    text.toLowerCase().includes(query),
  );

/**
 * The saved articles a filter and a search keep, in saved order. The search matches title,
 * source and summary, ignoring case and surrounding spaces.
 * @param {readonly SavedArticle[]} articles Saved articles, tagged by kind.
 * @param {SavedFilter} filter Which kind to keep; "both" counts as either.
 * @param {string} query The search text.
 * @returns {readonly SavedArticle[]} The articles to list.
 */
const filterSavedArticles = (
  articles: readonly SavedArticle[],
  filter: SavedFilter,
  query: string,
): readonly SavedArticle[] => {
  const normalizedQuery = query.trim().toLowerCase();
  return articles.filter(
    (article) =>
      matchesSavedFilter(article, filter) && matchesSavedQuery(article, normalizedQuery),
  );
};

const stripStructuredArticleBlock = (digest: string): string =>
  digest.replace(STRUCTURED_ARTICLE_BLOCK, "").trim();

const requestQueueDigest = async (articles: readonly NewsArticle[]): Promise<string> => {
  const summaries = articles.map((article) => toQueueArticleSummary(article));
  const response = await fetch(`${API_BASE_URL}/api/queue/digest`, {
      body: JSON.stringify({
        articles: summaries,
        grouped: groupArticleSummaries(summaries),
      }),
      headers: { "Content-Type": "application/json" },
      method: "POST",
    });
  if (!response.ok) {
    throw new Error(`Queue digest failed with status ${response.status}`);
  }

  const payload: unknown = await response.json();
  const parsed = QueueDigestResponseSchema.safeParse(payload);
  if (!parsed.success) {
    throw new Error("Queue digest returned an invalid payload");
  }
  const digest = parsed.data.digest ?? parsed.data.content ?? "";
  return stripStructuredArticleBlock(digest);
};
export { filterSavedArticles, mergeSavedArticles, requestQueueDigest };
export type { SavedArticle, SavedFilter };
