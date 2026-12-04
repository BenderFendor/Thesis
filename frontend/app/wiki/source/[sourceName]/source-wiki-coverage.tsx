"use client";

import { useMemo } from "react";
import type { ReactElement } from "react";
import { useQuery } from "@tanstack/react-query";
import { ArticleDetailModal } from "@/components/article-detail-modal";
import { Panel } from "@/features/wiki/ui/wiki-primitives";
import { useArticleDetail } from "@/hooks/use-article-detail";
import { useNewsIndex } from "@/hooks/use-news-index";
import { fetchSources } from "@/lib/api";
import type { NewsSource } from "@/lib/api";
import { CoverageActions } from "./source-wiki-coverage-actions";
import { CoverageResults } from "./source-wiki-coverage-cards";

const SOURCES_STALE_MS = 60 * 1000;

const getCoverageEyebrow = (loading: boolean, count: number): string => {
  if (loading) {
    return "Stored articles, loading";
  }
  return `${count} stored articles, newest first`;
};

const useCatalogSource = (sourceName: string): NewsSource | undefined => {
  const { data } = useQuery({
    queryFn: fetchSources,
    queryKey: ["all-sources"],
    staleTime: SOURCES_STALE_MS,
  });
  return data?.find((source) => source.name === sourceName);
};

/**
 * Latest stored articles for one outlet, with its catalog actions and the article reader.
 * @param {Readonly<{ sourceName: string }>} props The catalog source name the backend filters by.
 * @returns {ReactElement} The coverage section.
 */
const SourceWikiCoverage = ({ sourceName }: Readonly<{ sourceName: string }>): ReactElement => {
  const source = useCatalogSource(sourceName);
  const sources = useMemo(() => [sourceName], [sourceName]);
  const news = useNewsIndex({ enabled: sourceName.length > 0, mode: "browse", sources });
  const { article, close: handleClose, isOpen, open: handleOpen } = useArticleDetail();
  return (
    <Panel title="Latest Coverage" eyebrow={getCoverageEyebrow(news.isLoading, news.articles.length)}>
      <div className="space-y-4">
        {source !== undefined && <CoverageActions source={source} />}
        <CoverageResults articles={news.articles} loading={news.isLoading} onOpen={handleOpen} />
        <ArticleDetailModal
          article={article}
          isOpen={isOpen}
          onClose={handleClose}
        />
      </div>
    </Panel>
  );
};

export { SourceWikiCoverage };
