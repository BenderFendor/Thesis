"use client";

import { useCallback, useState } from "react";
import type { ReactElement } from "react";
import { SlidersHorizontal } from "lucide-react";

import { BottomSheet } from "@/components/ui/bottom-sheet";
import { cn } from "@/lib/utils";
import type { HeaderBarProps } from "@/app/news-page-model";
import { CategorySelect, SortSelect } from "@/app/news-page-header-controls";

/** Views that fill the screen with an image or the globe; the header floats over them. */
const IMMERSIVE_VIEWS = new Set<HeaderBarProps["currentView"]>(["globe", "scroll"]);

const VIEW_TITLES = {
  blindspot: "Blindspot",
  globe: "World",
  grid: "Browse",
  "live-news": "Live",
  scroll: "Feed",
} as const satisfies Record<HeaderBarProps["currentView"], string>;

/**
 * Header surface: transparent over immersive views, a solid bar that stays below the status
 * bar elsewhere.
 * @param {boolean} immersive Whether the view fills the screen under the header.
 * @returns {string} The surface classes.
 */
const surfaceClass = (immersive: boolean): string => {
  if (immersive) {
    return "pointer-events-none absolute inset-x-0 top-0 bg-gradient-to-b from-black/75 via-black/30 to-transparent pb-6";
  }
  // The page's scroll container already starts below the status bar inset (the root's
  // padding), so the header sticks at its top edge.
  return "sticky top-0 border-b border-white/[0.06] bg-black/90 backdrop-blur-xl";
};

/**
 * The filter button's label for screen readers, naming an active source lens.
 * @param {Readonly<HeaderBarProps>} header The header state.
 * @returns {string} The label.
 */
const filterLabel = (header: Readonly<HeaderBarProps>): string => {
  if (header.lens === "all") {
    return "Filters";
  }
  return `Filters, showing ${header.activeLensLabel}`;
};

/**
 * The sort the header shows: topic sorting in the grid's topic mode, article sorting elsewhere.
 * @param {Readonly<HeaderBarProps>} header The header state.
 * @returns {Readonly<{ isTopicMode: boolean; value: string }>} The mode and current value.
 */
const sortChoice = (header: Readonly<HeaderBarProps>) => {
  if (header.currentView === "grid" && header.gridMode === "topic") {
    return { isTopicMode: true, value: header.topicSortMode };
  }
  return { isTopicMode: false, value: header.sortMode };
};

const FieldLabel = ({ label }: Readonly<{ label: string }>) => (
  <p className="px-3 pb-2 pt-3 font-mono text-xs uppercase tracking-widest text-muted-foreground">{label}</p>
);

const SourcesButton = ({ label, onClick }: Readonly<{ label: string; onClick: () => void }>) => (
  <button className="mx-3 flex min-h-12 w-[calc(100%-1.5rem)] items-center justify-between rounded-xl border border-white/10 bg-white/[0.03] px-4 text-left text-base text-foreground active:bg-white/[0.08]" onClick={onClick} type="button">
    <span>{label}</span>
    <span className="font-mono text-xs uppercase tracking-widest text-primary">Change</span>
  </button>
);

const FilterFields = ({ header, onSources }: Readonly<{ header: HeaderBarProps; onSources: () => void }>) => {
  const handleCategoryChange = header.onCategoryChange;
  const handleSortModeChange = header.onSortModeChange;
  const sort = sortChoice(header);
  return (
    <div className="pb-2">
      <FieldLabel label="Category" />
      <CategorySelect activeCategory={header.activeCategory} categories={header.categories} isGlobeView={false} onCategoryChange={handleCategoryChange} />
      <FieldLabel label="Sort" />
      <SortSelect isGlobeView={false} isTopicMode={sort.isTopicMode} onSortModeChange={handleSortModeChange} sortValue={sort.value} />
      <FieldLabel label="Sources" />
      <SourcesButton label={header.activeLensLabel} onClick={onSources} />
    </div>
  );
};

const FilterSheet = ({
  header,
  onOpenChange,
  open,
}: Readonly<{ header: HeaderBarProps; onOpenChange: (open: boolean) => void; open: boolean }>) => {
  const handleSources = useCallback(() => {
    onOpenChange(false);
    header.onOpenSidebar();
  }, [header, onOpenChange]);
  return (
    <BottomSheet description={`${header.articleCount} articles indexed.`} onOpenChange={onOpenChange} open={open} title="Filters">
      <FilterFields header={header} onSources={handleSources} />
    </BottomSheet>
  );
};

const FilterButton = ({ header, onClick }: Readonly<{ header: HeaderBarProps; onClick: () => void }>) => (
  <button aria-label={filterLabel(header)} className="pointer-events-auto relative flex h-11 w-11 items-center justify-center rounded-full text-foreground active:bg-white/10" onClick={onClick} type="button">
    <SlidersHorizontal aria-hidden className="h-5 w-5" strokeWidth={1.75} />
    {header.lens !== "all" && <span aria-hidden className="absolute right-2.5 top-2.5 h-2 w-2 rounded-full bg-primary" />}
  </button>
);

/**
 * The home page header on phones: the view's name and one Filters button that opens category,
 * sort and source choices in a bottom sheet. It replaces the desktop header below md.
 * @param {Readonly<{ header: HeaderBarProps }>} props The header state and handlers.
 * @returns {ReactElement} The header and its filter sheet.
 */
const MobileHeader = ({ header }: Readonly<{ header: HeaderBarProps }>): ReactElement => {
  const [open, setOpen] = useState(false);
  const handleOpen = useCallback(() => {
    setOpen(true);
  }, []);
  return (
    <header className={cn("z-40 flex h-[4.25rem] items-center justify-between pl-5 pr-2 pt-3 md:hidden", surfaceClass(IMMERSIVE_VIEWS.has(header.currentView)))}>
      <h1 className="font-serif text-[1.75rem] leading-none text-foreground">{VIEW_TITLES[header.currentView]}</h1>
      <FilterButton header={header} onClick={handleOpen} />
      <FilterSheet header={header} onOpenChange={setOpen} open={open} />
    </header>
  );
};

export { MobileHeader };
