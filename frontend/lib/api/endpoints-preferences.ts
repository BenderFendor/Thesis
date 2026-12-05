import { z } from "zod";

import { api } from "./client";

const FavoriteSourcesSchema = z.object({
  saved: z.boolean(),
  source_ids: z.array(z.string()),
});

type FavoriteSources = z.infer<typeof FavoriteSourcesSchema>;

const FAVORITE_SOURCES_PATH = "/api/preferences/favorite-sources";

/**
 * The favourite sources saved in the database, or null when the server cannot be reached.
 * @returns {Promise<FavoriteSources | null>} The saved list and whether one was ever saved.
 */
const fetchFavoriteSources = async (): Promise<FavoriteSources | null> => {
  try {
    return await api(FAVORITE_SOURCES_PATH, FavoriteSourcesSchema);
  } catch (error) {
    console.error("Failed to load favourite sources:", error);
    return null;
  }
};

/**
 * Replace the favourite sources saved in the database.
 * @param {readonly string[]} sourceIds The new list.
 * @returns {Promise<boolean>} Whether the server saved it.
 */
const saveFavoriteSources = async (sourceIds: readonly string[]): Promise<boolean> => {
  try {
    await api(FAVORITE_SOURCES_PATH, FavoriteSourcesSchema, {
      body: JSON.stringify({ source_ids: sourceIds }),
      headers: { "Content-Type": "application/json" },
      method: "PUT",
    });
    return true;
  } catch (error) {
    console.error("Failed to save favourite sources:", error);
    return false;
  }
};

export type { FavoriteSources };
export { fetchFavoriteSources, saveFavoriteSources };
