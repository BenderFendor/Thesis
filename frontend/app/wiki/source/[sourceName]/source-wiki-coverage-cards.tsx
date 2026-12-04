"use client";

import { useCallback, useMemo, useState } from "react";
import type { ReactElement } from "react";
import { ArticleCardDate } from "@/components/article-card-date";
import { SafeImage } from "@/components/safe-image";
import { Button } from "@/components/ui/button";
import type { NewsArticle } from "@/lib/api";
import { isUsableImage } from "@/lib/article-image";

interface CoverageResultsProps {
  readonly articles: readonly NewsArticle[];
  readonly loading: boolean;
  readonly onOpen: (article: NewsArticle) => void;
}

const PAGE_SIZE = 12;
const LOADING_SKELETONS = [0, 1, 2, 3, 4, 5] as const;

const CoverageMedia = ({ article }: Readonly<{ article: Readonly<NewsArticle> }>): ReactElement | null => {
  if (!isUsableImage(article.image)) {
    return null;
  }
  return (
    <div className="relative aspect-[16/9] w-full overflow-hidden bg-muted">
      <SafeImage
        src={article.image}
        alt=""
        fill
        sizes="(min-width: 1280px) 25vw, (min-width: 768px) 50vw, 100vw"
        className="object-cover grayscale transition duration-500 group-hover:grayscale-0"
      />
    </div>
  );
};

const CoverageText = ({ article }: Readonly<{ article: Readonly<NewsArticle> }>): ReactElement => (
  <div className="space-y-2 p-4">
    <p className="font-mono text-xs uppercase tracking-wider text-muted-foreground">
      <ArticleCardDate date={article.publishedAt} />
    </p>
    <h3 className="line-clamp-2 font-serif text-base leading-snug transition-colors group-hover:text-primary">
      {article.title}
    </h3>
    <p className="line-clamp-2 text-sm text-muted-foreground">{article.summary}</p>
  </div>
);

const CoverageCard = ({
  article,
  onOpen,
}: Readonly<{ article: Readonly<NewsArticle>; onOpen: (article: NewsArticle) => void }>): ReactElement => {
  const handleClick = useCallback(() => {
    onOpen(article);
  }, [article, onOpen]);
  return (
    <button
      type="button"
      onClick={handleClick}
      className="group flex h-full flex-col overflow-hidden rounded-lg border border-border bg-card text-left transition-colors hover:border-primary/40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
    >
      <CoverageMedia article={article} />
      <CoverageText article={article} />
    </button>
  );
};

const CoverageLoading = (): ReactElement => (
  <div className="grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-3" aria-busy="true">
    {LOADING_SKELETONS.map((skeletonId) => (
      <div
        key={`coverage-loading-${skeletonId}`}
        className="aspect-[4/3] animate-pulse rounded-lg border border-border bg-muted"
      />
    ))}
  </div>
);

const CoverageMoreButton = ({
  remaining,
  onMore,
}: Readonly<{ remaining: number; onMore: () => void }>): ReactElement | null => {
  if (remaining <= 0) {
    return null;
  }
  return (
    <Button variant="outline" size="sm" onClick={onMore}>
      Show {Math.min(PAGE_SIZE, remaining)} more of {remaining}
    </Button>
  );
};

const CoverageGrid = ({
  articles,
  onOpen,
}: Readonly<{ articles: readonly NewsArticle[]; onOpen: (article: NewsArticle) => void }>): ReactElement => {
  const [visibleCount, setVisibleCount] = useState(PAGE_SIZE);
  const visible = useMemo(() => articles.slice(0, visibleCount), [articles, visibleCount]);
  const handleMore = useCallback(() => {
    setVisibleCount((count) => count + PAGE_SIZE);
  }, []);
  return (
    <div className="space-y-4">
      <div className="grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-3">
        {visible.map((article) => (
          <CoverageCard key={article.url || article.id} article={article} onOpen={onOpen} />
        ))}
      </div>
      <CoverageMoreButton remaining={articles.length - visible.length} onMore={handleMore} />
    </div>
  );
};

/**
 * Stored-article cards for one outlet, revealed twelve at a time.
 * @param {CoverageResultsProps} props Articles, loading state and the open handler.
 * @returns {ReactElement} Loading skeletons, an empty note, or the card grid.
 */
const CoverageResults = ({ articles, loading, onOpen }: CoverageResultsProps): ReactElement => {
  if (loading) {
    return <CoverageLoading />;
  }
  if (articles.length === 0) {
    return (
      <p className="rounded-lg border border-dashed border-border px-4 py-10 text-center text-sm text-muted-foreground">
        No stored articles from this source yet.
      </p>
    );
  }
  return <CoverageGrid articles={articles} onOpen={onOpen} />;
};

export { CoverageResults };
