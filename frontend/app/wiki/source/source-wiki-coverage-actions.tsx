"use client";

import { useCallback } from "react";
import type { ReactElement } from "react";
import Link from "next/link";
import { Bug, ExternalLink, Star } from "lucide-react";
import { Button, buttonVariants } from "@/components/ui/button";
import { useDebugMode } from "@/hooks/use-debug-mode";
import { useFavorites } from "@/hooks/use-favorites";
import type { NewsSource } from "@/lib/api";
import { sourceDebugHref } from "@/lib/routes";

interface CoverageActionsProps {
  readonly source: Readonly<NewsSource>;
}

const getFavoriteIconClassName = (favorite: boolean): string => {
  if (favorite) {
    return "h-3.5 w-3.5 fill-primary text-primary";
  }
  return "h-3.5 w-3.5";
};

const getFavoriteLabel = (favorite: boolean): string => {
  if (favorite) {
    return "Favorited";
  }
  return "Favorite";
};

const FavoriteButton = ({ source }: CoverageActionsProps): ReactElement => {
  const { isFavorite, toggleFavorite } = useFavorites();
  const favorite = isFavorite(source.id);
  const handleToggle = useCallback(() => {
    toggleFavorite(source.id);
  }, [source.id, toggleFavorite]);
  return (
    <Button variant="outline" size="sm" onClick={handleToggle} aria-pressed={favorite}>
      <Star className={getFavoriteIconClassName(favorite)} />
      {getFavoriteLabel(favorite)}
    </Button>
  );
};

const OUTLINE_LINK_CLASS = buttonVariants({ size: "sm", variant: "outline" });

const SiteLink = ({ source }: CoverageActionsProps): ReactElement => (
  <a href={source.url} target="_blank" rel="noopener noreferrer" className={OUTLINE_LINK_CLASS} data-slot="button">
    <ExternalLink className="h-3.5 w-3.5" />
    Visit site
  </a>
);

const DebugLink = ({ source }: CoverageActionsProps): ReactElement => (
  <Link
    href={sourceDebugHref(source.name)}
    className={OUTLINE_LINK_CLASS}
    data-slot="button"
  >
    <Bug className="h-3.5 w-3.5" />
    Feed debug
  </Link>
);

/**
 * Catalog actions for an outlet: favorite toggle, site link, and feed debug in debug mode.
 * @param {CoverageActionsProps} props The catalog source.
 * @returns {ReactElement} The action row.
 */
const CoverageActions = ({ source }: CoverageActionsProps): ReactElement => {
  const debugMode = useDebugMode();
  return (
    <div className="flex flex-wrap gap-2">
      <FavoriteButton source={source} />
      <SiteLink source={source} />
      {debugMode && <DebugLink source={source} />}
    </div>
  );
};

export { CoverageActions };
