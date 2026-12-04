import { ArticleTab } from "@/components/cluster-detail-modal-article";
import { Tabs } from "@/components/ui/tabs";
import type { ClusterArticle } from "@/lib/api";
import { articleContentQueryKey } from "@/lib/article-content";
import { renderWithQueryClient } from "@/test-utils/render-with-query-client";
import { describe, expect, it } from "@jest/globals";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen } from "@testing-library/react";

const article: ClusterArticle = {
  id: 7,
  image_url: null,
  source: "Example News",
  title: "An observed article",
  url: "https://publisher.example/news/article",
};
const likedIds = new Set<number>();
const isArticleInQueue = (): boolean => false;
const handleClose = (): void => {};
const handleLike = (): void => {};
const handleQueueToggle = (): void => {};
const contentRef = { current: null };

const articleTab = (content?: string | null) => (
  <Tabs value="7">
    <ArticleTab
      activeContent={content}
      article={article}
      contentRef={contentRef}
      isArticleInQueue={isArticleInQueue}
      likedIds={likedIds}
      loadingArticleId={null}
      onClose={handleClose}
      onLike={handleLike}
      onQueueToggle={handleQueueToggle}
    />
  </Tabs>
);

describe("cluster article retrieval states", () => {
  it("replaces pending retrieval with unavailable or fetched text instead of a permanent loader", () => {
    const view = renderWithQueryClient(articleTab());
    expect(screen.getByText(/Loading.*article/u)).toBeInTheDocument();

    view.rerender(articleTab(null));
    expect(screen.queryByText(/Loading.*article/u)).not.toBeInTheDocument();
    expect(screen.getByText(/could not find the article text/u)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Read Original" })).toHaveAttribute("href", article.url);

    view.rerender(articleTab("The fetched publisher text remains readable."));
    expect(screen.getByText("The fetched publisher text remains readable.")).toBeInTheDocument();
  });

  it("names a publisher block instead of a generic failure", () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    client.setQueryData(articleContentQueryKey(article.url), {
      error: "Publisher blocked automated access with a verification page",
      text: null,
    });
    render(<QueryClientProvider client={client}>{articleTab(null)}</QueryClientProvider>);
    expect(screen.getByText(/blocks automated readers/u)).toBeInTheDocument();
    expect(screen.queryByText(/could not find the article text/u)).not.toBeInTheDocument();
  });
});
