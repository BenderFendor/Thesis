import { z } from "zod";

import { fetchFavoriteSources, saveFavoriteSources } from "@/lib/api";
import {
  STORAGE_KEYS,
  createStorageSchema,
  getStorageSnapshot,
  saveToStorage,
} from "@/lib/storage";

const NO_FAVORITES: readonly string[] = [];
const FavoriteIdsSchema = createStorageSchema(z.array(z.string()));
/** The first sync of this page load, shared by every component that reads favourites. */
interface FavoriteSyncState {
  initial: Promise<void> | null;
}

const syncState: FavoriteSyncState = { initial: null };

const readLocalFavorites = (): readonly string[] =>
  getStorageSnapshot(STORAGE_KEYS.FAVORITE_SOURCES, NO_FAVORITES, FavoriteIdsSchema);

/**
 * Save favourite sources on this device and in the database, which other apps on the same
 * data (the phone seeded from a desktop snapshot) read.
 * @param {readonly string[]} sourceIds The new list.
 */
const saveFavorites = (sourceIds: readonly string[]): void => {
  saveToStorage(STORAGE_KEYS.FAVORITE_SOURCES, [...sourceIds]);
  // The request reports its own failure; the local list stays saved either way.
  void saveFavoriteSources(sourceIds);
};

/**
 * Take the database's list when one was saved. Otherwise offer this device's list, which
 * moves favourites kept only in a browser's storage into the database once.
 * @returns {Promise<void>} Resolves when the lists agree or the server is unreachable.
 */
const syncWithDatabase = async (): Promise<void> => {
  const stored = await fetchFavoriteSources();
  if (stored === null) {
    return;
  }
  if (stored.saved) {
    saveToStorage(STORAGE_KEYS.FAVORITE_SOURCES, stored.source_ids);
    return;
  }
  const local = readLocalFavorites();
  if (local.length > 0) {
    await saveFavoriteSources(local);
  }
};

/**
 * Sync favourite sources with the database once per page load.
 * @returns {Promise<void>} The first sync.
 */
const syncFavoritesOnce = (): Promise<void> => {
  syncState.initial ??= syncWithDatabase();
  return syncState.initial;
};

/** Forget the first sync; tests start each case from a fresh page load. */
const clearFavoriteSyncState = (): void => {
  syncState.initial = null;
};

export { clearFavoriteSyncState, saveFavorites, syncFavoritesOnce };
