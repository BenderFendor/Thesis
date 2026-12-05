import type { NewsArticle } from "@/lib/api";
import { formatShortDate } from "@/lib/date-formatters";
import { hasText } from "@/lib/utils";
import { isUsableImage } from "@/lib/article-image";

const QUEUE_PREVIEW_LIMIT = 5;
const LIST_POSITION_OFFSET = 1;

const articleKey = (article: Readonly<Pick<NewsArticle, "id" | "url">>): string =>
  `${article.id}:${article.url}`;

const hasUsableArticleImage = (article: Readonly<{ image?: string | null }>): boolean =>
  isUsableImage(article.image);

// The line above a saved article's title: its source and publication date, for example
// "The Guardian · Oct 22".
const savedArticleKicker = (
  article: Readonly<Pick<NewsArticle, "publishedAt" | "source">>,
): string => {
  const date = formatShortDate(article.publishedAt);
  if (!hasText(date)) {
    return article.source;
  }
  return `${article.source} · ${date}`;
};

export {
  LIST_POSITION_OFFSET,
  QUEUE_PREVIEW_LIMIT,
  articleKey,
  hasUsableArticleImage,
  savedArticleKicker,
};
