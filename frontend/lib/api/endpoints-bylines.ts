import { z } from "zod";
import { ApiJsonValueSchema } from "./response-schemas-shared";
import { api, query } from "./client";

const BylineTierSchema = z.object({
  label: z.enum(["verified", "strong", "likely", "unmatched"]),
  rule: z.number().int(),
  score: z.number(),
});

const BylineCardSchema = z.object({
  alias_id: z.number().int(),
  articles: z.number().int().nonnegative(),
  first_article: z.string().nullable(),
  is_collective: z.boolean(),
  last_article: z.string().nullable(),
  name: z.string(),
  outlet: z.string(),
  reporter_id: z.number().int().nullable(),
  resolution: z.string().nullable(),
  tier: BylineTierSchema.nullable(),
  wikidata_qid: z.string().nullable(),
});

const BylineArticleSchema = z.object({
  id: z.number().int(),
  published_at: z.string().nullable(),
  source: z.string(),
  title: z.string(),
  url: z.string(),
});

const BylineWikidataSchema = z.object({
  candidates: ApiJsonValueSchema,
  explanation: z.string().nullable(),
  qid: z.string().nullable(),
  score: z.number().nullable(),
  state: z.string(),
});

const BylineCoAuthorSchema = z.object({
  alias_id: z.number().int(),
  name: z.string(),
  outlet: z.string(),
  shared_articles: z.number().int().nonnegative(),
});

const BylineLinkedAliasSchema = z.object({
  alias_id: z.number().int(),
  name: z.string(),
  outlet: z.string(),
  reason: z.string(),
});

const BylineProfileSchema = BylineCardSchema.extend({
  author_pages: z.array(z.string()),
  co_authors: z.array(BylineCoAuthorSchema),
  evidence: z.array(z.string()),
  linked_aliases: z.array(BylineLinkedAliasSchema),
  recent_articles: z.array(BylineArticleSchema),
  same_as: z.array(z.string()),
  wikidata: BylineWikidataSchema.nullable(),
});

type BylineCard = z.infer<typeof BylineCardSchema>;
type BylineProfile = z.infer<typeof BylineProfileSchema>;

const fetchBylines = (
  params: Readonly<{
    include_collective?: boolean;
    limit?: number;
    offset?: number;
    outlet?: string;
    search?: string;
  }> = {},
): Promise<BylineCard[]> =>
  api(`/api/bylines${query(params)}`, z.array(BylineCardSchema));

const fetchBylineProfile = (aliasId: number): Promise<BylineProfile> =>
  api(`/api/bylines/${aliasId}`, BylineProfileSchema);

export { fetchBylineProfile, fetchBylines };
export type { BylineCard, BylineProfile };
