import { Inbox, Loader2, Plus, Search, SearchX } from "lucide-react";
import type { ChangeEventHandler, KeyboardEventHandler, ReactElement } from "react";
import { useCallback } from "react";
import Link from "next/link";
import { buttonVariants } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import { SavedArticleActions, SavedArticleRow } from "@/app/saved/saved-article-row";
import { articleKey } from "@/app/saved/saved-workspace-helpers";
import type { SavedFilter } from "@/app/saved/saved-workspace-model";
import type {
  ArticleRowProps,
  ControllerProps,
  EmptyStateProps,
  SavedController,
  SavedReadonlyNewsArticle,
} from "@/app/saved/saved-workspace-types";

const EmptyState = (props: Readonly<EmptyStateProps>): ReactElement => {
  const { description, icon: Icon, showBrowseLink = false, title } = props;
  return (
    <div className="flex flex-col items-center px-6 py-16 text-center md:py-24">
      <div className="mb-5 flex h-14 w-14 items-center justify-center rounded-full border border-white/10 bg-white/[0.03]">
        <Icon aria-hidden="true" className="h-6 w-6 text-primary" />
      </div>
      <h2 className="font-serif text-2xl text-foreground">{title}</h2>
      <p className="mt-2 max-w-sm text-sm leading-relaxed text-muted-foreground">{description}</p>
      {showBrowseLink && (
        <Link href="/" className={cn(buttonVariants(), "mt-6 h-11 px-6")} data-slot="button">
          Browse the news
        </Link>
      )}
    </div>
  );
};

const LoadingState = (props: Readonly<{ label: string }>): ReactElement => (
  <div className="flex items-center justify-center py-16 text-sm text-muted-foreground">
    <Loader2 aria-hidden="true" className="mr-3 h-5 w-5 animate-spin text-primary" />
    {props.label}
  </div>
);

interface FilterOption {
  readonly count: number;
  readonly filter: SavedFilter;
  readonly label: string;
}

const filterOptions = (controller: SavedController): readonly FilterOption[] => [
  { count: controller.allSavedArticles.length, filter: "all", label: "All" },
  { count: controller.bookmarks.length, filter: "bookmark", label: "Bookmarks" },
  { count: controller.likedArticles.length, filter: "liked", label: "Liked" },
];

const filterButtonClassName = (active: boolean): string =>
  cn(
    "inline-flex h-9 flex-1 items-center justify-center gap-1.5 rounded-md px-3 font-mono text-[11px] uppercase tracking-[0.12em] transition-colors md:flex-none",
    active && "bg-white/10 text-foreground shadow-sm",
    !active && "text-muted-foreground hover:text-foreground",
  );

const FilterButton = (
  props: Readonly<{ active: boolean; onSelect: (filter: SavedFilter) => void; option: FilterOption }>,
): ReactElement => {
  const { onSelect, option } = props;
  const select = useCallback(() => {
    onSelect(option.filter);
  }, [onSelect, option.filter]);
  return (
    <button
      type="button"
      aria-pressed={props.active}
      onClick={select}
      className={filterButtonClassName(props.active)}
    >
      {option.label}
      <span className="text-muted-foreground/70">{option.count}</span>
    </button>
  );
};

const FilterSwitch = (props: Readonly<ControllerProps>): ReactElement => {
  const { controller } = props;
  const handleSelect = useCallback(
    (filter: SavedFilter) => {
      controller.setArticleFilter(filter);
    },
    [controller],
  );
  return (
    <fieldset className="flex rounded-lg border border-white/5 bg-white/5 p-1">
      <legend className="sr-only">Show</legend>
      {filterOptions(controller).map((option) => (
        <FilterButton
          key={option.filter}
          active={controller.articleFilter === option.filter}
          onSelect={handleSelect}
          option={option}
        />
      ))}
    </fieldset>
  );
};

const ArticleSearch = (props: Readonly<ControllerProps>): ReactElement => {
  const { controller } = props;
  const change = useCallback<ChangeEventHandler<HTMLInputElement>>(
    (event) => {
      controller.setArticleQuery(event.target.value);
    },
    [controller],
  );
  return (
    <label className="relative block md:w-72">
      <span className="sr-only">Search saved articles</span>
      <Search
        aria-hidden="true"
        className="pointer-events-none absolute left-3.5 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground"
      />
      <input
        type="search"
        value={controller.articleQuery}
        onChange={change}
        placeholder="Search saved articles..."
        className="h-11 w-full rounded-lg border border-white/5 bg-white/5 pl-10 pr-3 text-sm text-foreground placeholder:text-muted-foreground focus:border-primary/40 focus:outline-none"
      />
    </label>
  );
};

const ArticleToolbar = (props: Readonly<ControllerProps>): ReactElement => (
  <div className="flex flex-col gap-3 md:flex-row-reverse md:items-center md:justify-between">
    <ArticleSearch controller={props.controller} />
    <FilterSwitch controller={props.controller} />
  </div>
);

const ArticleItem = (props: Readonly<ArticleRowProps>): ReactElement => {
  const { article, controller } = props;
  const handleOpen = useCallback(
    (opened: SavedReadonlyNewsArticle) => {
      controller.openArticle(opened);
    },
    [controller],
  );
  return (
    <SavedArticleRow article={article} onOpen={handleOpen}>
      <SavedArticleActions article={article} controller={controller} />
    </SavedArticleRow>
  );
};

const ArticleList = (props: Readonly<ControllerProps>): ReactElement => {
  const { controller } = props;
  if (controller.visibleArticles.length === 0) {
    return (
      <EmptyState
        icon={SearchX}
        title="Nothing matches"
        description="No saved article matches this filter and search."
      />
    );
  }
  return (
    <ul className="divide-y divide-white/[0.06]">
      {controller.visibleArticles.map((article) => (
        <ArticleItem key={articleKey(article)} article={article} controller={controller} />
      ))}
    </ul>
  );
};

// Saved articles: a filter by kind, a search, then the list; an invitation to browse when
// nothing is saved yet.
const ArticlesSection = (props: Readonly<ControllerProps>): ReactElement => {
  const { controller } = props;
  if (controller.loading) {
    return <LoadingState label="Loading saved articles..." />;
  }
  if (controller.allSavedArticles.length === 0) {
    return (
      <EmptyState
        icon={Inbox}
        title="Nothing saved yet"
        description="Bookmark or like a story and it appears here, ready to read later."
        showBrowseLink
      />
    );
  }
  return (
    <div className="space-y-2">
      <ArticleToolbar controller={controller} />
      <ArticleList controller={controller} />
    </div>
  );
};

const ShelfForm = (props: Readonly<ControllerProps>): ReactElement => {
  const { controller } = props;
  const change = useCallback<ChangeEventHandler<HTMLInputElement>>(
    (event) => {
      controller.setNewShelfName(event.target.value);
    },
    [controller],
  );
  const handleCreate = useCallback(() => {
    controller.createShelf();
  }, [controller]);
  const keyDown = useCallback<KeyboardEventHandler<HTMLInputElement>>(
    (event) => {
      if (event.key === "Enter") {
        controller.createShelf();
      }
    },
    [controller],
  );
  return (
    <div className="flex gap-2">
      <input
        value={controller.newShelfName}
        onChange={change}
        onKeyDown={keyDown}
        placeholder="New shelf name"
        aria-label="New shelf name"
        className="h-11 min-w-0 flex-1 rounded-lg border border-white/5 bg-white/5 px-3 text-sm text-foreground placeholder:text-muted-foreground focus:border-primary/40 focus:outline-none md:h-10"
      />
      <button
        type="button"
        onClick={handleCreate}
        disabled={controller.shelfPending || controller.newShelfName.trim().length === 0}
        aria-label="Create shelf"
        className="inline-flex h-11 w-11 flex-none items-center justify-center rounded-lg border border-white/10 text-primary transition-colors hover:bg-white/5 disabled:opacity-40 md:h-10 md:w-10"
      >
        <Plus aria-hidden="true" className="h-4 w-4" />
      </button>
    </div>
  );
};

const ShelfList = (props: Readonly<ControllerProps>): ReactElement => {
  const { controller } = props;
  if (controller.shelvesLoading) {
    return <p className="text-sm text-muted-foreground">Loading shelves...</p>;
  }
  if (controller.shelves === undefined || controller.shelves.length === 0) {
    return (
      <p className="text-sm leading-relaxed text-muted-foreground">
        Group reading by topic, open question or claim trail.
      </p>
    );
  }
  return (
    <ul className="space-y-1">
      {controller.shelves.map((shelf) => (
        <li key={shelf.id ?? shelf.name} className="rounded-md px-1 py-1.5">
          <p className="text-sm text-foreground">{shelf.name}</p>
          {(shelf.description?.trim().length ?? 0) > 0 && (
            <p className="text-xs text-muted-foreground">{shelf.description}</p>
          )}
        </li>
      ))}
    </ul>
  );
};

interface RailPanelProps {
  readonly children: Readonly<ReactElement> | readonly Readonly<ReactElement>[];
  readonly count: number;
  readonly label: string;
}

// A rail panel: a mono label with a count, then its content.
const RailPanel = (props: Readonly<RailPanelProps>): ReactElement => (
  <section className="rounded-2xl border border-white/[0.08] bg-white/[0.02] p-5">
    <h2 className="mb-4 flex items-center justify-between font-mono text-[11px] uppercase tracking-[0.18em] text-muted-foreground">
      {props.label}
      <span className="text-primary">{props.count}</span>
    </h2>
    {props.children}
  </section>
);

const ShelvesPanel = (props: Readonly<ControllerProps>): ReactElement => (
  <RailPanel label="Research shelves" count={props.controller.shelves?.length ?? 0}>
    <ShelfList controller={props.controller} />
    <div className="mt-4">
      <ShelfForm controller={props.controller} />
    </div>
  </RailPanel>
);

export { ArticlesSection, EmptyState, RailPanel, ShelvesPanel };
