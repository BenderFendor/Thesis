import type { ReactElement } from "react";
import { useCallback } from "react";
import { ArticleDetailModal } from "@/components/article-detail-modal";
import { Tabs } from "@/components/ui/tabs";
import type { ControllerProps } from "@/app/saved/saved-workspace-types";
import type { SavedSection } from "@/app/saved/use-saved-workspace-controller";
import { SectionContents } from "@/app/saved/saved-workspace-tabs";
import {
  LoadIssuesNotice,
  SectionTabs,
  WorkspaceHeader,
} from "@/app/saved/saved-workspace-shell";

const isSavedSection = (value: string): value is SavedSection =>
  value === "articles" || value === "queue" || value === "highlights";

// The Saved page: title, the Articles, Queue and Highlights sections, and the reader.
const SavedWorkspaceView = (props: Readonly<ControllerProps>): ReactElement => {
  const { controller } = props;
  const close = useCallback(() => {
    controller.closeArticle();
  }, [controller]);
  const changeSection = useCallback(
    (value: string) => {
      if (isSavedSection(value)) {
        controller.setActiveTab(value);
      }
    },
    [controller],
  );
  return (
    <Tabs
      value={controller.activeTab}
      onValueChange={changeSection}
      className="min-h-screen gap-0 bg-[var(--news-bg-primary)]"
    >
      <WorkspaceHeader controller={controller} />
      <SectionTabs controller={controller} />
      <div className="mx-auto w-full max-w-6xl px-4 pb-16 pt-4 md:px-8 md:pt-8">
        <LoadIssuesNotice controller={controller} />
        <SectionContents controller={controller} />
      </div>
      <ArticleDetailModal
        article={controller.selectedArticle}
        isOpen={controller.isArticleModalOpen}
        onClose={close}
      />
    </Tabs>
  );
};

export { SavedWorkspaceView };
