import { ArticleTab } from "@/components/cluster-detail-modal-article";
import { Tabs } from "@/components/ui/tabs";
import type { ClusterArticle } from "@/lib/api";
import { renderWithQueryClient } from "@/test-utils/render-with-query-client";
import { describe, expect, it } from "@jest/globals";
import { screen } from "@testing-library/react";

const article: ClusterArticle = {
  id: 7,
  image_url: null,
  source: "Example News",
  title: "An observed article",
  url: "https://publisher.example/news/article",
};
const likedIds = new Set<number>();
const isArticleInQueue = (): boolean => false;
const handleClose = (): void => { };
const handleLike = (): void => { };
const handleQueueToggle = (): void => { };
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
    expect(screen.getByText(/Full article text is unavailable/u)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Read Original" })).toHaveAttribute("href", article.url);

    view.rerender(articleTab("The fetched publisher text remains readable."));
    expect(screen.getByText("The fetched publisher text remains readable.")).toBeInTheDocument();
  });
});
