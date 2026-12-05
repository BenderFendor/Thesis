import { Bookmark, ExternalLink, Heart, ListChecks, ListPlus, ListX } from "lucide-react";
import type { ReactElement } from "react";
import { useCallback } from "react";
import { SafeImage } from "@/components/safe-image";
import { cn, hasText } from "@/lib/utils";
import {
  hasUsableArticleImage,
  savedArticleKicker,
} from "@/app/saved/saved-workspace-helpers";
import type {
  ArticleRowProps,
  IconActionProps,
  QueueRowProps,
  SavedArticleRowProps,
  SavedReadonlyNewsArticle,
} from "@/app/saved/saved-workspace-types";

const ICON_ACTION_CLASS_NAME =
  "inline-flex h-11 w-11 items-center justify-center rounded-full transition-colors hover:bg-white/5 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary/60 md:h-9 md:w-9";

const toneClassName = (tone: IconActionProps["tone"], pressed: boolean): string => {
  if (!pressed) {
    return "text-muted-foreground hover:text-foreground";
  }
  if (tone === "like") {
    return "text-status-error";
  }
  if (tone === "save") {
    return "text-primary";
  }
  return "text-foreground";
};

const IconAction = (props: Readonly<IconActionProps>): ReactElement => {
  const Icon = props.icon;
  const pressed = props.pressed === true;
  const filled = pressed && props.tone !== undefined && props.tone !== "plain";
  return (
    <button
      type="button"
      aria-label={props.label}
      aria-pressed={props.pressed}
      title={props.label}
      onClick={props.onClick}
      className={cn(ICON_ACTION_CLASS_NAME, toneClassName(props.tone, pressed))}
    >
      <Icon aria-hidden="true" className={cn("h-[18px] w-[18px]", filled && "fill-current")} />
    </button>
  );
};

const SourceLink = (props: Readonly<{ url: string }>): ReactElement => (
  <a
    href={props.url}
    target="_blank"
    rel="noopener noreferrer"
    aria-label="Open at the source"
    title="Open at the source"
    className={cn(ICON_ACTION_CLASS_NAME, "text-muted-foreground hover:text-foreground")}
  >
    <ExternalLink aria-hidden="true" className="h-[18px] w-[18px]" />
  </a>
);

const RowThumbnail = (props: Readonly<{ article: SavedReadonlyNewsArticle }>): ReactElement => (
  <div className="relative h-[76px] w-[76px] flex-none overflow-hidden rounded-lg bg-white/5 md:h-24 md:w-36">
    <SafeImage
      src={props.article.image}
      alt=""
      fill
      className="object-cover"
      sizes="(min-width: 768px) 144px, 76px"
    />
  </div>
);

const RowText = (props: Readonly<{ article: SavedReadonlyNewsArticle }>): ReactElement => {
  const { article } = props;
  return (
    <div className="min-w-0 flex-1">
      <p className="truncate font-mono text-[11px] uppercase tracking-[0.14em] text-primary/80">
        {savedArticleKicker(article)}
      </p>
      <h3 className="mt-1.5 line-clamp-3 font-serif text-[1.2rem] leading-[1.2] text-foreground transition-colors group-hover:text-primary md:text-[1.35rem]">
        {article.title}
      </h3>
      {hasText(article.summary) && (
        <p className="mt-2 line-clamp-2 text-sm leading-relaxed text-muted-foreground max-md:hidden">
          {article.summary}
        </p>
      )}
    </div>
  );
};

const RowOpenButton = (
  props: Readonly<{ article: SavedReadonlyNewsArticle; onOpen: () => void }>,
): ReactElement => (
  <button
    type="button"
    onClick={props.onOpen}
    className="group flex min-w-0 flex-1 items-start gap-3 rounded-md text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary/60 md:gap-5"
  >
    <RowText article={props.article} />
    {hasUsableArticleImage(props.article) && <RowThumbnail article={props.article} />}
  </button>
);

const RowPosition = (props: Readonly<{ position: number }>): ReactElement => (
  <span className="w-6 flex-none pt-0.5 font-mono text-xs text-primary" aria-hidden="true">
    {String(props.position).padStart(2, "0")}
  </span>
);

// A saved article: source and date, title, the summary on wider screens and a thumbnail.
// The text and picture open the reader; the actions (children) sit underneath, aligned
// with the text.
const SavedArticleRow = (props: Readonly<SavedArticleRowProps>): ReactElement => {
  const { article, onOpen, position } = props;
  const handleOpen = useCallback(() => {
    onOpen(article);
  }, [article, onOpen]);
  return (
    <li className="py-4 md:py-5">
      <div className="flex gap-3 md:gap-5">
        {position !== undefined && <RowPosition position={position} />}
        <RowOpenButton article={article} onOpen={handleOpen} />
      </div>
      <div
        className={cn(
          "-ml-2.5 mt-1.5 flex items-center gap-0.5 md:mt-2",
          position !== undefined && "pl-9 md:pl-11",
        )}
      >
        {props.children}
      </div>
    </li>
  );
};

const queueIcon = (inQueue: boolean): IconActionProps["icon"] => {
  if (inQueue) {
    return ListChecks;
  }
  return ListPlus;
};

const queueLabel = (inQueue: boolean): string => {
  if (inQueue) {
    return "Remove from reading queue";
  }
  return "Add to reading queue";
};

// Bookmark, like, queue and source: what a saved article offers in the Articles section.
const SavedArticleActions = (props: Readonly<ArticleRowProps>): ReactElement => {
  const { article, controller } = props;
  const inQueue = controller.isArticleInQueue(article.url);
  const bookmark = useCallback(() => {
    void controller.toggleBookmark(article.id);
  }, [article.id, controller]);
  const like = useCallback(() => {
    void controller.toggleLike(article.id);
  }, [article.id, controller]);
  const queue = useCallback(() => {
    controller.toggleQueue(article);
  }, [article, controller]);
  return (
    <>
      <IconAction
        icon={Bookmark}
        label="Bookmark"
        onClick={bookmark}
        pressed={controller.bookmarkIds.has(article.id)}
        tone="save"
      />
      <IconAction
        icon={Heart}
        label="Like"
        onClick={like}
        pressed={controller.likedIds.has(article.id)}
        tone="like"
      />
      <IconAction icon={queueIcon(inQueue)} label={queueLabel(inQueue)} onClick={queue} />
      <SourceLink url={article.url} />
    </>
  );
};

// A queued article: its place in the queue, and remove and source actions.
const QueueArticleRow = (props: Readonly<QueueRowProps>): ReactElement => {
  const { article, controller, position } = props;
  const handleOpen = useCallback(
    (opened: SavedReadonlyNewsArticle) => {
      controller.openArticle(opened);
    },
    [controller],
  );
  const handleRemove = useCallback(() => {
    controller.toggleQueue(article);
  }, [article, controller]);
  return (
    <SavedArticleRow article={article} onOpen={handleOpen} position={position}>
      <IconAction icon={ListX} label="Remove from reading queue" onClick={handleRemove} />
      <SourceLink url={article.url} />
    </SavedArticleRow>
  );
};

export { QueueArticleRow, SavedArticleActions, SavedArticleRow };
