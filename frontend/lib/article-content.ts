import { API_BASE_URL } from "@/lib/api/client";
import { z } from "zod";

const ARTICLE_CONTENT_RESPONSE_SCHEMA = z.object({
  error: z.string().nullish(),
  full_text: z.string().optional(),
  text: z.string().optional(),
});

interface ArticleExtraction {
  readonly text: string | null;
  /** Backend explanation when no text was extracted. */
  readonly error: string | null;
}

const articleContentQueryKey = (articleUrl: string) => ["article-full-text", articleUrl] as const;

type ArticleContentResponse = z.infer<typeof ARTICLE_CONTENT_RESPONSE_SCHEMA>;

const toArticleExtraction = ({
  text,
  full_text: fullText,
  error,
}: Readonly<ArticleContentResponse>): ArticleExtraction => {
  const extracted = [text, fullText].find((candidate) => candidate !== undefined && candidate !== "");
  if (extracted !== undefined) {
    return { error: null, text: extracted };
  }
  return { error: error ?? null, text: null };
};

const fetchArticleExtraction = async (
  articleUrl: string,
  signal?: Readonly<AbortSignal>,
): Promise<ArticleExtraction> => {
  const response = await fetch(
    `${API_BASE_URL}/article/extract?url=${encodeURIComponent(articleUrl)}`,
    { signal },
  );
  if (!response.ok) {
    throw new Error(`Article extraction failed (${response.status})`);
  }
  const parsed = ARTICLE_CONTENT_RESPONSE_SCHEMA.safeParse(await response.json());
  if (!parsed.success) {
    throw new Error("Article extraction returned an invalid response");
  }
  return toArticleExtraction(parsed.data);
};

const fetchArticleContentText = async (
  articleUrl: string,
  signal?: Readonly<AbortSignal>,
): Promise<string | null> => {
  const extraction = await fetchArticleExtraction(articleUrl, signal);
  return extraction.text;
};

/**
 * Reader-facing explanation for an article whose text could not be shown.
 * @param {string | null | undefined} error The extraction failure reported by the backend, if any.
 * @returns {string} One sentence naming why the text is missing.
 */
const describeUnavailableText = (error: string | null | undefined): string => {
  const reason = error?.toLowerCase() ?? "";
  if (reason.includes("blocked automated access")) {
    return "This publisher blocks automated readers, so the full text cannot be shown here.";
  }
  if (reason.includes("subscription") || reason.includes("sign-in")) {
    return "This article is behind a subscription or sign-in on the publisher's site.";
  }
  return "Scoop could not find the article text on the publisher's page.";
};

export {
  articleContentQueryKey,
  describeUnavailableText,
  fetchArticleContentText,
  fetchArticleExtraction,
  type ArticleExtraction,
};
