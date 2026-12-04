import { z } from "zod";
import { ApiError, api } from "./client";

// Reader-facing profile context read from Wikidata, Commons and Wikipedia. A 404 means no
// profile has been read yet, which pages show as "not yet researched" rather than as an error.

const EntityProfileFactSchema = z.object({
  label: z.string(),
  values: z.array(z.string()),
});

const EntityProfileImageSchema = z.object({
  artist: z.string().nullable(),
  license: z.string().nullable(),
  page_url: z.string().nullable(),
  thumb_url: z.string(),
});

const EntityProfileSchema = z.object({
  description: z.string().nullable(),
  entity_id: z.string(),
  facts: z.array(EntityProfileFactSchema),
  fetched_at: z.string(),
  image: EntityProfileImageSchema.nullable(),
  official_website: z.string().nullable(),
  qid: z.string(),
  wikidata_url: z.string(),
  wikipedia_extract: z.string().nullable(),
  wikipedia_url: z.string().nullable(),
});

type EntityProfile = z.infer<typeof EntityProfileSchema>;

const profileOrNull = async (path: string): Promise<EntityProfile | null> => {
  try {
    return await api(path, EntityProfileSchema);
  } catch (error) {
    if (error instanceof ApiError && error.status === 404) {
      return null;
    }
    throw error;
  }
};

const fetchEntityProfile = (entityId: string): Promise<EntityProfile | null> =>
  profileOrNull(`/api/wiki/profiles/entities/${encodeURIComponent(entityId)}`);

const fetchSourceProfile = (
  sourceName: string,
): Promise<EntityProfile | null> =>
  profileOrNull(`/api/wiki/profiles/sources/${encodeURIComponent(sourceName)}`);

export { fetchEntityProfile, fetchSourceProfile };
export type { EntityProfile };
