"use client";

import { saveFavorites, syncFavoritesOnce } from "@/lib/favorite-sources-sync";
import {
  STORAGE_KEYS,
  createStorageSchema,
  getStorageSnapshot,
  subscribeToStorageKey,
} from "@/lib/storage";
import { useCallback, useEffect, useMemo, useSyncExternalStore } from "react";
import { z } from "zod";

const EMPTY_FAVORITE_IDS: string[] = [],
  StringArraySchema = createStorageSchema(z.array(z.string())),
  toggleFavoriteId = (favoriteIds: readonly string[], sourceId: string): void => {
    const updated = new Set(favoriteIds);
    if (updated.has(sourceId)) {
      updated.delete(sourceId);
    } else {
      updated.add(sourceId);
    }
    saveFavorites([...updated]);
  },
  updateMultipleFavorites = (
    favoriteIds: readonly string[],
    sourceIds: readonly string[],
    shouldAdd: boolean,
  ): void => {
    const updated = new Set(favoriteIds);
    sourceIds.forEach((id) => {
      if (shouldAdd) {
        updated.add(id);
      } else {
        updated.delete(id);
      }
    });
    saveFavorites([...updated]);
  },
  useFavorites = () => {
    useEffect(() => {
      void syncFavoritesOnce();
    }, []);
    const clearFavorites = useCallback(() => {
        saveFavorites([]);
      }, []),
      favoriteIds = useSyncExternalStore(
        (onChange) => subscribeToStorageKey(STORAGE_KEYS.FAVORITE_SOURCES, onChange),
        () =>
          getStorageSnapshot(
            STORAGE_KEYS.FAVORITE_SOURCES,
            EMPTY_FAVORITE_IDS,
            StringArraySchema,
          ),
        () => EMPTY_FAVORITE_IDS,
      ),
      favorites = useMemo(() => new Set(favoriteIds), [favoriteIds]),
      isFavorite = useCallback((sourceId: string): boolean => favorites.has(sourceId), [favorites]),
      persistAddedFavorites = useCallback(
        (sourceIds: readonly string[]) => {
          updateMultipleFavorites(favoriteIds, sourceIds, true);
        },
        [favoriteIds],
      ),
      persistRemovedFavorites = useCallback(
        (sourceIds: readonly string[]) => {
          updateMultipleFavorites(favoriteIds, sourceIds, false);
        },
        [favoriteIds],
      ),
      toggleFavorite = useCallback(
        (sourceId: string) => {
          toggleFavoriteId(favoriteIds, sourceId);
        },
        [favoriteIds],
      );

    return {
      addMultipleFavorites: persistAddedFavorites,
      clearFavorites,
      favorites,
      isFavorite,
      isLoaded: true,
      removeMultipleFavorites: persistRemovedFavorites,
      toggleFavorite,
    };
  };

export { useFavorites };
