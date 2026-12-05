import { ListOrdered, Loader2, Sparkles, X } from "lucide-react";
import type { ReactElement } from "react";
import { useCallback } from "react";
import ReactMarkdown from "react-markdown";
import { cn } from "@/lib/utils";
import { QueueArticleRow } from "@/app/saved/saved-article-row";
import {
  LIST_POSITION_OFFSET,
  QUEUE_PREVIEW_LIMIT,
  articleKey,
} from "@/app/saved/saved-workspace-helpers";
import { EmptyState, RailPanel } from "@/app/saved/saved-workspace-article-view";
import type { ControllerProps, SavedReadonlyNewsArticle } from "@/app/saved/saved-workspace-types";

const DigestIcon = (props: Readonly<{ loading: boolean }>): ReactElement => {
  if (props.loading) {
    return <Loader2 aria-hidden="true" className="h-4 w-4 animate-spin" />;
  }
  return <Sparkles aria-hidden="true" className="h-4 w-4" />;
};

const digestLabel = (loading: boolean): string => {
  if (loading) {
    return "Writing digest...";
  }
  return "Reading digest";
};

const DigestButton = (props: Readonly<ControllerProps & { className?: string }>): ReactElement => {
  const { controller } = props;
  const generate = useCallback(() => {
    void controller.generateDigest();
  }, [controller]);
  return (
    <button
      type="button"
      onClick={generate}
      disabled={controller.digestLoading || controller.queuedArticles.length === 0}
      className={cn(
        "inline-flex h-11 items-center justify-center gap-2 rounded-lg border border-primary/30 bg-primary/10 px-4 text-sm text-primary transition-colors hover:bg-primary/15 disabled:opacity-40 md:h-10",
        props.className,
      )}
    >
      <DigestIcon loading={controller.digestLoading} />
      {digestLabel(controller.digestLoading)}
    </button>
  );
};

const DigestHeader = (props: Readonly<{ onClose: () => void }>): ReactElement => (
  <div className="mb-3 flex items-center justify-between">
    <h2 className="font-mono text-[11px] uppercase tracking-[0.18em] text-primary">
      Reading digest
    </h2>
    <button
      type="button"
      onClick={props.onClose}
      aria-label="Close the digest"
      className="-mr-2 inline-flex h-11 w-11 items-center justify-center rounded-full text-muted-foreground hover:bg-white/5 hover:text-foreground md:h-9 md:w-9"
    >
      <X aria-hidden="true" className="h-4 w-4" />
    </button>
  </div>
);

// The digest of the queue, once written, with a button to put it away.
const DigestPanel = (props: Readonly<ControllerProps>): ReactElement | null => {
  const { controller } = props;
  const handleHide = useCallback(() => {
    controller.hideDigest();
  }, [controller]);
  if (!controller.showDigest || controller.digest === undefined) {
    return null;
  }
  return (
    <section className="relative rounded-2xl border border-primary/20 bg-primary/[0.04] p-5 md:p-7">
      <DigestHeader onClose={handleHide} />
      <div className="prose prose-invert max-w-none prose-headings:font-serif prose-headings:font-normal">
        <ReactMarkdown>{controller.digest}</ReactMarkdown>
      </div>
    </section>
  );
};

// The reading queue in order, with the digest above it.
const QueueSection = (props: Readonly<ControllerProps>): ReactElement => {
  const { controller } = props;
  if (controller.queuedArticles.length === 0) {
    return (
      <EmptyState
        icon={ListOrdered}
        title="The queue is empty"
        description="Add saved articles or stories from the feed to read them in order, then ask for a digest of the lot."
      />
    );
  }
  return (
    <div className="space-y-4">
      <div className="flex flex-col gap-3 md:flex-row md:items-center md:justify-between">
        <p className="text-sm text-muted-foreground">Read in order, or ask for one digest of the lot.</p>
        <DigestButton controller={controller} />
      </div>
      <DigestPanel controller={controller} />
      <ol className="divide-y divide-white/[0.06]">
        {controller.queuedArticles.map((article, index) => (
          <QueueArticleRow
            key={articleKey(article)}
            article={article}
            controller={controller}
            position={index + LIST_POSITION_OFFSET}
          />
        ))}
      </ol>
    </div>
  );
};

const QueuePreviewItem = (
  props: Readonly<ControllerProps & { article: SavedReadonlyNewsArticle; position: number }>,
): ReactElement => {
  const { article, controller } = props;
  const open = useCallback(() => {
    controller.openArticle(article);
  }, [article, controller]);
  return (
    <li>
      <button
        type="button"
        onClick={open}
        className="flex w-full items-baseline gap-3 rounded-md py-1.5 text-left hover:text-primary"
      >
        <span className="font-mono text-[11px] text-primary">
          {String(props.position).padStart(2, "0")}
        </span>
        <span className="line-clamp-2 font-serif text-[0.95rem] leading-snug">{article.title}</span>
      </button>
    </li>
  );
};

const QueuePreviewList = (props: Readonly<ControllerProps>): ReactElement => {
  const { controller } = props;
  const hidden = controller.queuedArticles.length - QUEUE_PREVIEW_LIMIT;
  return (
    <>
      <ol className="space-y-1">
        {controller.queuedArticles.slice(0, QUEUE_PREVIEW_LIMIT).map((article, index) => (
          <QueuePreviewItem
            key={articleKey(article)}
            article={article}
            controller={controller}
            position={index + LIST_POSITION_OFFSET}
          />
        ))}
      </ol>
      {hidden > 0 && <p className="mt-2 text-xs text-muted-foreground">and {hidden} more</p>}
    </>
  );
};

// The first articles in the queue, beside the article list on wide screens.
const QueuePanel = (props: Readonly<ControllerProps>): ReactElement => {
  const { controller } = props;
  const showQueue = useCallback(() => {
    controller.setActiveTab("queue");
  }, [controller]);
  if (controller.queuedArticles.length === 0) {
    return (
      <RailPanel label="Reading queue" count={0}>
        <p className="text-sm leading-relaxed text-muted-foreground">
          Add articles with the list button to read them in order.
        </p>
      </RailPanel>
    );
  }
  return (
    <RailPanel label="Reading queue" count={controller.queuedArticles.length}>
      <QueuePreviewList controller={controller} />
      <div className="mt-4 flex gap-2">
        <DigestButton controller={controller} className="flex-1" />
        <button
          type="button"
          onClick={showQueue}
          className="h-10 rounded-lg px-3 text-sm text-muted-foreground hover:bg-white/5 hover:text-foreground"
        >
          Open
        </button>
      </div>
    </RailPanel>
  );
};

export { QueuePanel, QueueSection };
