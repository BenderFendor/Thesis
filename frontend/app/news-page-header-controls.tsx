import { useCallback } from "react";
import { cn } from "@/lib/utils";
import type { CategoryOption, SelectChangeEvent } from "@/app/news-page-model";

interface CategorySelectProps {
  readonly categories: readonly CategoryOption[];
  readonly activeCategory: string;
  readonly onCategoryChange: (category: string) => void;
  readonly isGlobeView: boolean;
}

interface SortSelectProps {
  readonly isGlobeView: boolean;
  readonly isTopicMode: boolean;
  readonly sortValue: string;
  readonly onSortModeChange: (value: string) => void;
}

const getSelectPaddingClass = (isGlobeView: boolean): string => {
  if (isGlobeView) {
    return "py-0.5";
  }
  return "py-1";
};

const getSortOptions = (isTopicMode: boolean) => {
  if (isTopicMode) {
    return (
      <>
        <option value="sources" className="bg-[#0a0a0a]">
          Sources
        </option>
        <option value="articles" className="bg-[#0a0a0a]">
          Articles
        </option>
        <option value="recent" className="bg-[#0a0a0a]">
          Recent
        </option>
      </>
    );
  }
  return (
    <>
      <option value="favorites" className="bg-[#0a0a0a]">
        Favorites
      </option>
      <option value="newest" className="bg-[#0a0a0a]">
        Newest
      </option>
    </>
  );
};

const CategorySelect = (props: Readonly<CategorySelectProps>) => {
  const { categories, activeCategory, onCategoryChange, isGlobeView } = props;
  const handleChange = useCallback(
    (event: SelectChangeEvent) => {
      onCategoryChange(event.target.value);
    },
    [onCategoryChange],
  );
  return (
    <div
      className={cn(
        "flex items-center gap-1.5 rounded-sm border border-white/5 bg-white/[0.03] p-1",
        isGlobeView && "bg-black/25 backdrop-blur-xl",
      )}
    >
      <span
        className={cn(
          "px-1.5 text-xs font-mono uppercase tracking-widest text-muted-foreground/40 sm:px-2",
          isGlobeView && "sr-only sm:not-sr-only",
        )}
      >
        Category
      </span>
      <select
        value={activeCategory}
        onChange={handleChange}
        className={cn(
          "min-w-0 flex-1 cursor-pointer border-none bg-transparent px-1 font-mono text-xs uppercase tracking-widest text-foreground/80 focus:ring-0 sm:px-2",
          getSelectPaddingClass(isGlobeView),
        )}
      >
        {categories.map((category) => (
          <option key={category.id} value={category.id} className="bg-[#0a0a0a]">
            {category.label}
          </option>
        ))}
      </select>
    </div>
  );
};

const SortSelect = (props: Readonly<SortSelectProps>) => {
  const { isGlobeView, isTopicMode, sortValue, onSortModeChange } = props;
  const handleChange = useCallback(
    (event: SelectChangeEvent) => {
      onSortModeChange(event.target.value);
    },
    [onSortModeChange],
  );
  return (
    <div
      className={cn(
        "flex items-center gap-1.5 rounded-sm border border-white/5 bg-white/[0.03] p-1",
        isGlobeView && "bg-black/25 backdrop-blur-xl",
      )}
    >
      <span
        className={cn(
          "px-1.5 text-xs font-mono uppercase tracking-widest text-muted-foreground/40 sm:px-2",
          isGlobeView && "sr-only sm:not-sr-only",
        )}
      >
        Sort
      </span>
      <select
        value={sortValue}
        onChange={handleChange}
        className={cn(
          "min-w-0 flex-1 cursor-pointer border-none bg-transparent px-1 font-mono text-xs uppercase tracking-widest text-foreground/80 focus:ring-0 sm:px-2",
          getSelectPaddingClass(isGlobeView),
        )}
      >
        {getSortOptions(isTopicMode)}
      </select>
    </div>
  );
};

export {
  CategorySelect,
  SortSelect,
};
