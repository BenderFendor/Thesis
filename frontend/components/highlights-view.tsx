"use client";

import { Highlighter, Search, Trash2 } from "lucide-react";
import type { ChangeEventHandler, Dispatch, SetStateAction } from "react";
import { useCallback, useEffect, useMemo, useState } from "react";
import { deleteHighlight, getAllHighlights } from "@/lib/api";
import type { Highlight } from "@/lib/api";
import { hasText } from "@/lib/utils";
import { toast } from "sonner";

/** The colour a highlight was made in: the bar beside its quote and its filter dot. */
const COLOR_CLASSES = {
  blue: "bg-sky-400",
  green: "bg-emerald-400",
  purple: "bg-violet-400",
  red: "bg-rose-400",
  yellow: "bg-amber-300",
} as const satisfies Record<Highlight["color"], string>;
const FILTER_COLORS = ["yellow", "blue", "red"] as const;
type FilterColor = (typeof FILTER_COLORS)[number];

interface HighlightCardProps {
  readonly highlight: Highlight;
  readonly onDelete: (highlightId: number | undefined) => void;
}

interface HighlightFilterButtonProps {
  readonly active: boolean;
  readonly color: FilterColor;
  readonly onFilterChange: (color: FilterColor) => void;
}

interface HighlightsFilterButtonsProps {
  readonly filterColor: Highlight["color"] | null;
  readonly onFilterChange: (color: FilterColor | null) => void;
}

interface HighlightsFilterBarProps {
  readonly filterColor: Highlight["color"] | null;
  readonly onFilterChange: (color: FilterColor | null) => void;
  readonly onSearchChange: (value: string) => void;
  readonly searchTerm: string;
}

interface HighlightsResultProps {
  readonly filtered: readonly Highlight[];
  readonly onDelete: (highlightId: number | undefined) => void;
}

interface HighlightsContentProps extends HighlightsFilterBarProps {
  readonly filtered: readonly Highlight[];
  readonly onDelete: (highlightId: number | undefined) => void;
}

interface HighlightsController {
  readonly filterColor: Highlight["color"] | null;
  readonly filtered: readonly Highlight[];
  readonly handleDelete: (highlightId: number | undefined) => void;
  readonly handleFilterChange: (color: FilterColor | null) => void;
  readonly handleSearchChange: (value: string) => void;
  readonly loading: boolean;
  readonly searchTerm: string;
}

interface LoadedHighlightsState {
  readonly highlights: readonly Highlight[];
  readonly loading: boolean;
  readonly setHighlights: Dispatch<SetStateAction<Highlight[]>>;
}

interface HighlightDeleteAction {
  readonly handleDelete: (highlightId: number | undefined) => Promise<void>;
}

const sourceHost = (url: string): string => url.replace(/^https?:\/\/(?:www\.)?/u, "").split("/")[0] ?? url;

const HighlightCardFooter = ({ highlight, onDelete }: Readonly<HighlightCardProps>) => {
  const handleDelete = useCallback(() => {
    onDelete(highlight.id);
  }, [highlight.id, onDelete]);
  return (
    <div className="mt-4 flex items-center justify-between gap-3">
      <a
        href={highlight.article_url}
        target="_blank"
        rel="noopener noreferrer"
        className="truncate font-mono text-[11px] uppercase tracking-[0.14em] text-primary/80 hover:text-primary"
      >
        {sourceHost(highlight.article_url)}
      </a>
      <button
        type="button"
        onClick={handleDelete}
        aria-label="Delete highlight"
        title="Delete highlight"
        className="-mr-2 inline-flex h-11 w-11 flex-none items-center justify-center rounded-full text-muted-foreground hover:bg-white/5 hover:text-foreground md:h-9 md:w-9"
      >
        <Trash2 aria-hidden="true" className="h-4 w-4" />
      </button>
    </div>
  );
};

const HighlightCard = ({ highlight, onDelete }: Readonly<HighlightCardProps>) => (
  <li className="relative break-inside-avoid rounded-2xl border border-white/[0.08] bg-white/[0.02] p-5 pl-6">
    <span
      aria-hidden="true"
      className={`absolute bottom-5 left-0 top-5 w-[3px] rounded-r ${COLOR_CLASSES[highlight.color]}`}
    />
    <blockquote className="font-serif text-lg leading-snug text-foreground">
      {highlight.highlighted_text}
    </blockquote>
    {hasText(highlight.note) && (
      <p className="mt-3 text-sm leading-relaxed text-muted-foreground">{highlight.note}</p>
    )}
    <HighlightCardFooter highlight={highlight} onDelete={onDelete} />
  </li>
);

const getColorLabel = (color: FilterColor): string =>
  `${color.charAt(0).toUpperCase()}${color.slice(1)}`;

const filterChipClassName = (active: boolean): string => {
  const base =
    "inline-flex h-9 flex-1 items-center justify-center gap-2 rounded-md px-3 font-mono text-[11px] uppercase tracking-[0.12em] transition-colors md:flex-none";
  if (active) {
    return `${base} bg-white/10 text-foreground shadow-sm`;
  }
  return `${base} text-muted-foreground hover:text-foreground`;
};

const HighlightFilterButton = ({
  active,
  color,
  onFilterChange,
}: Readonly<HighlightFilterButtonProps>) => {
  const handleClick = useCallback(() => {
    onFilterChange(color);
  }, [color, onFilterChange]);
  return (
    <button type="button" aria-pressed={active} onClick={handleClick} className={filterChipClassName(active)}>
      <span aria-hidden="true" className={`h-2 w-2 rounded-full ${COLOR_CLASSES[color]}`} />
      {getColorLabel(color)}
    </button>
  );
};

const HighlightsFilterButtons = ({
  filterColor,
  onFilterChange,
}: Readonly<HighlightsFilterButtonsProps>) => {
  const handleAllFilter = useCallback(() => {
    onFilterChange(null);
  }, [onFilterChange]);
  return (
    <fieldset className="flex rounded-lg border border-white/5 bg-white/5 p-1">
      <legend className="sr-only">Colour</legend>
      <button
        type="button"
        aria-pressed={filterColor === null}
        onClick={handleAllFilter}
        className={filterChipClassName(filterColor === null)}
      >
        All
      </button>
      {FILTER_COLORS.map((color) => (
        <HighlightFilterButton
          key={color}
          active={filterColor === color}
          color={color}
          onFilterChange={onFilterChange}
        />
      ))}
    </fieldset>
  );
};

const HighlightsFilterBar = ({
  filterColor,
  onFilterChange,
  onSearchChange,
  searchTerm,
}: Readonly<HighlightsFilterBarProps>) => {
  const handleSearchChange = useCallback<ChangeEventHandler<HTMLInputElement>>(
    (event) => {
      onSearchChange(event.target.value);
    },
    [onSearchChange],
  );
  return (
    <div className="flex flex-col gap-3 md:flex-row-reverse md:items-center md:justify-between">
      <label className="relative block md:w-72">
        <span className="sr-only">Search highlights</span>
        <Search
          aria-hidden="true"
          className="pointer-events-none absolute left-3.5 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground"
        />
        <input
          type="search"
          placeholder="Search highlights..."
          value={searchTerm}
          onChange={handleSearchChange}
          className="h-11 w-full rounded-lg border border-white/5 bg-white/5 pl-10 pr-3 text-sm text-foreground placeholder:text-muted-foreground focus:border-primary/40 focus:outline-none"
        />
      </label>
      <HighlightsFilterButtons filterColor={filterColor} onFilterChange={onFilterChange} />
    </div>
  );
};

const HighlightsEmptyState = () => (
  <div className="flex flex-col items-center px-6 py-16 text-center md:py-24">
    <div className="mb-5 flex h-14 w-14 items-center justify-center rounded-full border border-white/10 bg-white/[0.03]">
      <Highlighter aria-hidden="true" className="h-6 w-6 text-primary" />
    </div>
    <h2 className="font-serif text-2xl text-foreground">No highlights</h2>
    <p className="mt-2 max-w-sm text-sm leading-relaxed text-muted-foreground">
      Select text while reading an article to keep a passage and a note here.
    </p>
  </div>
);

const HighlightsResult = ({ filtered, onDelete }: Readonly<HighlightsResultProps>) => {
  if (filtered.length === 0) {
    return <HighlightsEmptyState />;
  }
  return (
    <ul className="space-y-3 md:columns-2 md:gap-4 md:space-y-0 md:[&>li]:mb-4">
      {filtered.map((highlight) => (
        <HighlightCard key={highlight.id} highlight={highlight} onDelete={onDelete} />
      ))}
    </ul>
  );
};

const HighlightsContent = ({
  filterColor,
  filtered,
  onDelete,
  onFilterChange,
  onSearchChange,
  searchTerm,
}: Readonly<HighlightsContentProps>) => (
  <div className="space-y-5">
    <HighlightsFilterBar
      filterColor={filterColor}
      onFilterChange={onFilterChange}
      onSearchChange={onSearchChange}
      searchTerm={searchTerm}
    />
    <HighlightsResult filtered={filtered} onDelete={onDelete} />
  </div>
);

const useLoadedHighlights = (): LoadedHighlightsState => {
  const [highlights, setHighlights] = useState<Highlight[]>([]);
  const [loading, setLoading] = useState(true);
  useEffect(() => {
    const fetchHighlights = async (): Promise<void> => {
      try {
        setLoading(true);
        const data = await getAllHighlights();
        setHighlights(data);
      } catch (error) {
        console.error("Failed to load highlights:", error);
        toast.error("Failed to load highlights");
      } finally {
        setLoading(false);
      }
    };
    void fetchHighlights();
  }, []);
  return { highlights, loading, setHighlights };
};

const filterHighlights = (
  highlights: readonly Highlight[],
  filterColor: Highlight["color"] | null,
  searchTerm: string,
): Highlight[] => {
  const normalizedSearchTerm = searchTerm.toLowerCase();
  return highlights
    .filter((highlight) => filterColor === null || highlight.color === filterColor)
    .filter(
      (highlight) =>
        highlight.highlighted_text.toLowerCase().includes(normalizedSearchTerm) ||
        highlight.article_url.toLowerCase().includes(normalizedSearchTerm),
    );
};

const useHighlightDelete = (
  setHighlights: Dispatch<SetStateAction<Highlight[]>>,
): HighlightDeleteAction => {
  const handleDelete = useCallback(
    async (highlightId: number | undefined): Promise<void> => {
      if (highlightId === undefined || highlightId === 0) {
        return;
      }
      try {
        await deleteHighlight(highlightId);
        setHighlights((previousHighlights) =>
          previousHighlights.filter((highlight) => highlight.id !== highlightId),
        );
        toast.success("Highlight deleted");
      } catch (error) {
        console.error("Failed to delete highlight:", error);
        toast.error("Failed to delete highlight");
      }
    },
    [setHighlights],
  );
  return { handleDelete };
};

const useHighlightsController = (): HighlightsController => {
  const { highlights, loading, setHighlights } = useLoadedHighlights();
  const [filterColor, setFilterColor] = useState<Highlight["color"] | null>(null);
  const [searchTerm, setSearchTerm] = useState("");
  const filtered = useMemo(
    () => filterHighlights(highlights, filterColor, searchTerm),
    [filterColor, highlights, searchTerm],
  );
  const handleFilterChange = useCallback((color: FilterColor | null) => {
    setFilterColor(color);
  }, []);
  const handleSearchChange = useCallback((value: string) => {
    setSearchTerm(value);
  }, []);
  const { handleDelete: deleteHighlightById } = useHighlightDelete(setHighlights);
  const handleDelete = useCallback(
    (highlightId: number | undefined) => {
      void deleteHighlightById(highlightId);
    },
    [deleteHighlightById],
  );
  return {
    filterColor,
    filtered,
    handleDelete,
    handleFilterChange,
    handleSearchChange,
    loading,
    searchTerm,
  };
};

const HighlightsView = () => {
  const controller = useHighlightsController();
  if (controller.loading) {
    return (
      <div className="flex items-center justify-center py-8">
        <div className="animate-spin">
          <Highlighter className="w-8 h-8 text-muted-foreground" />
        </div>
      </div>
    );
  }
  return (
    <HighlightsContent
      filterColor={controller.filterColor}
      filtered={controller.filtered}
      onDelete={controller.handleDelete}
      onFilterChange={controller.handleFilterChange}
      onSearchChange={controller.handleSearchChange}
      searchTerm={controller.searchTerm}
    />
  );
};

export { HighlightsView };
