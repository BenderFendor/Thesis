"use client";

import { Star } from "lucide-react";
import type { ReactElement } from "react";
import { SourceWikiLink } from "@/components/entity-links";
import { Button } from "@/components/ui/button";
import type { NewsArticle } from "@/lib/api";
import { SHELF_CLASS } from "./shelf";

/** Cards a phone shelf shows at once; a source with no more needs no "See all". */
const SHELF_VISIBLE_CARDS = 2;

interface GridSourceGroup {
  readonly articles: readonly NewsArticle[];
  readonly bias?: string;
  readonly credibility?: string;
  readonly sourceCountry?: string;
  readonly sourceId: string;
  readonly sourceName: string;
}

const sourceFavoriteClassName = (favorite: boolean): string => {
  if (favorite) {
    return "fill-amber-400 text-status-warn";
  }
  return "text-white/40";
};

interface SourceGroupIdentityProps {
  readonly group: GridSourceGroup;
  readonly isFavorite: (sourceId: string) => boolean;
  readonly onToggleFavorite: () => void;
}

const SourceGroupIdentity = ({
  children,
  group,
  isFavorite,
  onToggleFavorite,
}: Readonly<SourceGroupIdentityProps & { children: Readonly<ReactElement> | null }>) => (
  <div className="space-y-1 sm:space-y-3">
    <div className="flex items-center gap-2 sm:gap-4">
      <SourceWikiLink
        sourceName={group.sourceName}
        className="min-w-0 break-words font-serif text-2xl leading-none text-foreground max-md:text-[1.625rem] transition-colors hover:text-primary sm:text-4xl md:text-5xl"
      >
        {group.sourceName}
      </SourceWikiLink>
      <SourceGroupFavoriteButton
        isFavorite={isFavorite}
        onToggleFavorite={onToggleFavorite}
        sourceId={group.sourceId}
      />
      {children}
    </div>
  </div>
);

const SourceGroupFavoriteButton = ({
  isFavorite,
  onToggleFavorite,
  sourceId,
}: Readonly<{
  isFavorite: (sourceId: string) => boolean;
  onToggleFavorite: () => void;
  sourceId: string;
}>) => (
  <Button
        variant="ghost"
        size="sm"
        onClick={onToggleFavorite}
        aria-label="Favourite source"
        aria-pressed={isFavorite(sourceId)}
        className="h-8 w-8 shrink-0 rounded-full bg-white/5 p-0 max-md:-my-2 max-md:h-11 max-md:w-11 max-md:bg-transparent text-muted-foreground transition-all duration-300 hover:bg-white/10 hover:text-primary active:scale-95 sm:h-9 sm:w-9"
      >
    <Star className={`h-4 w-4 ${sourceFavoriteClassName(isFavorite(sourceId))}`} />
  </Button>
);

const SourceGroupStats = ({ group }: Readonly<{ group: GridSourceGroup }>) => (
  <div className="flex flex-wrap items-center gap-1.5 text-xs uppercase tracking-widest text-muted-foreground max-md:gap-x-3 max-md:font-mono max-md:text-[11px] max-md:tracking-wider sm:gap-2">
    <span className="rounded-full border border-white/10 bg-white/5 px-2 py-1 font-medium text-white/80 max-md:border-0 max-md:bg-transparent max-md:p-0 max-md:font-normal max-md:text-muted-foreground sm:px-3 sm:py-1.5">
      {group.articles.length} stories
    </span>
    {group.credibility !== undefined && group.credibility !== "" && (
      <span className="rounded-full border border-white/10 bg-white/5 px-2 py-1 font-medium text-white/80 max-md:border-0 max-md:bg-transparent max-md:p-0 max-md:font-normal max-md:text-muted-foreground sm:px-3 sm:py-1.5">
        {group.credibility} credibility
      </span>
    )}
    {group.bias !== undefined && group.bias !== "" && (
      <span className="rounded-full border border-white/10 bg-white/5 px-2 py-1 font-medium text-white/80 max-md:border-0 max-md:bg-transparent max-md:p-0 max-md:font-normal max-md:text-muted-foreground sm:px-3 sm:py-1.5">
        {group.bias} bias
      </span>
    )}
  </div>
);

interface SourceGroupHeaderProps extends SourceGroupIdentityProps {
  readonly isExpanded: boolean;
  readonly onToggleExpand: () => void;
}

/** Phones: two columns once the reader asks for every story from the source. */
const SHELF_GRID_CLASS = "max-md:grid-cols-2 max-md:gap-3";

/**
 * Phones: the source's stories as a shelf, or two columns once opened with "See all".
 * @param {boolean} isExpanded Whether the reader opened the shelf.
 * @returns {string} The story list's phone classes.
 */
const sourceArticleListClassName = (isExpanded: boolean): string => {
  if (isExpanded) {
    return SHELF_GRID_CLASS;
  }
  return SHELF_CLASS;
};

const shelfToggleLabel = (isExpanded: boolean): string => {
  if (isExpanded) {
    return "Less";
  }
  return "See all";
};

/**
 * Phones: open the shelf into a grid of every story from the source, or close it again.
 * @param {Readonly<{ articleCount: number; isExpanded: boolean; onToggleExpand: () => void }>} props
 *   The source's story count, whether the shelf is open, and the toggle.
 * @returns {React.JSX.Element | null} The toggle, or nothing when the shelf shows every story.
 */
const SourceShelfToggle = ({
  articleCount,
  isExpanded,
  onToggleExpand,
}: Readonly<{ articleCount: number; isExpanded: boolean; onToggleExpand: () => void }>) => {
  if (articleCount <= SHELF_VISIBLE_CARDS) {
    return null;
  }
  return (
    <button
      type="button"
      onClick={onToggleExpand}
      aria-expanded={isExpanded}
      className="-my-3.5 ml-auto shrink-0 py-3.5 pl-3 font-mono text-[11px] uppercase tracking-widest text-primary md:hidden"
    >
      {shelfToggleLabel(isExpanded)}
    </button>
  );
};

const SourceGroupHeader = ({
  group,
  isExpanded,
  isFavorite,
  onToggleExpand,
  onToggleFavorite,
}: Readonly<SourceGroupHeaderProps>) => (
  <div className="mb-2 flex flex-col gap-2 border-t border-white/10 pt-3 max-md:mb-3 max-md:gap-1 max-md:border-0 max-md:pt-0 sm:mb-6 sm:gap-4 sm:border-t-0 sm:pt-0 sm:pb-4 lg:flex-row lg:items-end lg:justify-between">
    <SourceGroupIdentity
      group={group}
      isFavorite={isFavorite}
      onToggleFavorite={onToggleFavorite}
    >
      <SourceShelfToggle
        articleCount={group.articles.length}
        isExpanded={isExpanded}
        onToggleExpand={onToggleExpand}
      />
    </SourceGroupIdentity>
    <SourceGroupStats group={group} />
  </div>
);

export type { GridSourceGroup };
export { SourceGroupHeader, sourceArticleListClassName };
