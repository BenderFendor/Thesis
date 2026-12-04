import { z } from "zod";
import { AtlasDateSchema, NullableDateSchema } from "./atlas-date-schema";

const AtlasEntityTypeSchema = z.enum(["outlet", "organization", "person", "reporter"]);
const AtlasRelationTypeSchema = z.enum([
  "ownership",
  "owned_by",
  "parent_org",
  "part_of",
  "publishes",
  "employed_by",
  "current_outlet",
  "coauthor",
  "shared_outlet",
  "founded_by",
  "sibling_via_owner",
]);
const AtlasConfidenceTierSchema = z.enum([
  "verified",
  "strong",
  "likely",
  "unresolved",
  "conflicting",
  "stale",
]);
const AtlasFactStatusSchema = z.enum(["candidate", "accepted", "disputed", "rejected", "superseded"]);
const AtlasLifecycleStateSchema = z.enum([
  "current",
  "historical",
  "proposed",
  "pending",
  "disputed",
  "rejected",
  "superseded",
]);
const AtlasEvidenceSchema = z.object({
  acceptance_decision: z.string().nullable().optional(),
  contradictions: z.array(z.string()).optional(),
  entailment: z.string().nullable().optional(),
  evidence_class: z.string().nullable().optional(),
  excerpt: z.string().nullable().optional(),
  id: z.string(),
  locator: z.record(z.string(), z.unknown()).default({}),
  policy_version: z.string().nullable().optional(),
  retrieved_at: NullableDateSchema,
  snapshot_sha256: z.string().nullable().optional(),
  source_name: z.string().nullable().optional(),
  source_type: z.string(),
  source_url: z.string().nullable().optional(),
});
const AtlasNodeSchema = z.object({
  analysis_scores: z.record(z.string(), z.number()).default({}),
  article_count: z.number().int().nonnegative().default(0),
  bias_rating: z.string().nullable().optional(),
  confidence_tier: AtlasConfidenceTierSchema.nullable().optional(),
  connection_count: z.number().int().nonnegative().default(0),
  country_code: z.string().nullable().optional(),
  credibility_score: z.number().nullable().optional(),
  current_parent: z.string().nullable().optional(),
  entity_type: AtlasEntityTypeSchema,
  evidence_coverage: z.string().default("not researched"),
  factual_reporting: z.string().nullable().optional(),
  flags: z.array(z.string()).default([]),
  freshness: z.string().default("unknown"),
  funding_type: z.string().nullable().optional(),
  id: z.string(),
  label: z.string(),
  ownership_connection_count: z.number().int().nonnegative().default(0),
  pending_change: z.string().nullable().optional(),
  profile_path: z.string().nullable().optional(),
  status: z.string().nullable().optional(),
  subtitle: z.string().nullable().optional(),
  unresolved_gap: z.string().nullable().optional(),
  updated_at: NullableDateSchema,
});
const AtlasEdgeSchema = z.object({
  acceptance_policy_version: z.string().nullable().optional(),
  accepted_fact: z.boolean().default(false),
  beneficial_interest: z.record(z.string(), z.string()).nullable().optional(),
  claim_ids: z.array(z.string()).default([]),
  confidence: z.number().min(0).max(1).nullable().optional(),
  confidence_tier: AtlasConfidenceTierSchema.nullable().optional(),
  direction: z.enum(["directed", "undirected"]).default("directed"),
  display_group: z.string(),
  economic_interest: z.record(z.string(), z.string()).nullable().optional(),
  evidence_count: z.number().int().nonnegative().default(0),
  evidence_preview: z.array(AtlasEvidenceSchema).default([]),
  evidence_root_count: z.number().int().nonnegative().default(0),
  fact_status: AtlasFactStatusSchema.default("candidate"),
  id: z.string(),
  is_inferred: z.boolean().default(false),
  last_verified_at: NullableDateSchema,
  lifecycle_state: AtlasLifecycleStateSchema.default("current"),
  ownership_percentage: z.number().nullable().optional(),
  predicate: z.string(),
  qualifiers: z.record(z.string(), z.unknown()).default({}),
  raw_relation_type: z.string().nullable().optional(),
  recorded_at: NullableDateSchema,
  relation_type: AtlasRelationTypeSchema,
  relation_type_deprecated: z.boolean().default(true),
  retracted_at: NullableDateSchema,
  source_id: z.string(),
  target_id: z.string(),
  valid_from: NullableDateSchema,
  valid_to: NullableDateSchema,
  voting_interest: z.record(z.string(), z.string()).nullable().optional(),
  weight: z.number().default(1),
});
const AtlasCoverageMetricSchema = z.object({
  denominator: z.number().int().nonnegative().default(0),
  numerator: z.number().int().nonnegative().default(0),
});
const AtlasStatsSchema = z.object({
  accepted_relationships: z.number().int().nonnegative().default(0),
  candidate_relationships: z.number().int().nonnegative().default(0),
  current_relationships: z.number().int().nonnegative().default(0),
  disputed_relationships: z.number().int().nonnegative().default(0),
  evidence_coverage: AtlasCoverageMetricSchema,
  ownership_coverage: AtlasCoverageMetricSchema,
  total_organizations: z.number().int().nonnegative().default(0),
  total_outlets: z.number().int().nonnegative().default(0),
  total_people: z.number().int().nonnegative().default(0),
  total_reporters: z.number().int().nonnegative().default(0),
  unresolved_source_links: z.number().int().nonnegative().default(0),
  visible_organizations: z.number().int().nonnegative().default(0),
  visible_outlets: z.number().int().nonnegative().default(0),
  visible_people: z.number().int().nonnegative().default(0),
  visible_relationships: z.number().int().nonnegative().default(0),
  visible_reporters: z.number().int().nonnegative().default(0),
});
const AtlasGraphFiltersSchema = z.object({
  accepted_only: z.boolean().optional(),
  as_of: NullableDateSchema,
  bias: z.array(z.string()).default([]),
  country: z.array(z.string()).default([]),
  entity_types: z.array(AtlasEntityTypeSchema).default([]),
  funding: z.array(z.string()).default([]),
  include_evidence_preview: z.boolean().default(true),
  known_at: NullableDateSchema,
  layout: z.enum(["clustered", "ownership", "geography", "radial"]).default("clustered"),
  limit_edges: z.number().int().positive().default(1500),
  limit_nodes: z.number().int().positive().default(350),
  min_confidence: z.number().min(0).max(1).default(0),
  neighbors: z.number().int().min(0).max(2).default(0),
  "q": z.string().nullable().optional(),
  relation_types: z.array(AtlasRelationTypeSchema).default([]),
  selected: z.string().nullable().optional(),
});
const AtlasGraphResponseSchema = z.object({
  applied_filters: AtlasGraphFiltersSchema,
  edges: z.array(AtlasEdgeSchema),
  generated_at: AtlasDateSchema,
  graph_version: z.string(),
  next_expansion_token: z.string().nullable().optional(),
  nodes: z.array(AtlasNodeSchema),
  stats: AtlasStatsSchema,
  truncated: z.boolean(),
  truncation_reason: z.string().nullable().optional(),
});
const AtlasStatsResponseSchema = z.object({
  by_entity_type: z.record(z.string(), z.number()),
  by_index_status: z.record(z.string(), z.number()),
  by_relation_type: z.record(z.string(), z.number()),
  generated_at: AtlasDateSchema,
  graph_version: z.string(),
  indexing_active: z.boolean(),
  last_indexed_at: NullableDateSchema,
  research_coverage: AtlasCoverageMetricSchema.default({ denominator: 0, numerator: 0 }),
  research_coverage_by_entity_type: z.record(z.string(), AtlasCoverageMetricSchema).default({}),
  stats: AtlasStatsSchema,
});
const AtlasSearchItemSchema = z.object({
  confidence_tier: AtlasConfidenceTierSchema.nullable().optional(),
  country_code: z.string().nullable().optional(),
  current_parent: z.string().nullable().optional(),
  entity_type: AtlasEntityTypeSchema,
  evidence_coverage: z.string().default("not researched"),
  freshness: z.string().default("unknown"),
  id: z.string(),
  label: z.string(),
  pending_change: z.string().nullable().optional(),
  profile_path: z.string().nullable().optional(),
  subtitle: z.string().nullable().optional(),
  unresolved_gap: z.string().nullable().optional(),
});
const AtlasSearchResponseSchema = z.object({
  organizations: z.array(AtlasSearchItemSchema),
  outlets: z.array(AtlasSearchItemSchema),
  people: z.array(AtlasSearchItemSchema),
  query: z.string(),
  reporters: z.array(AtlasSearchItemSchema),
});
const AtlasConnectionSchema = z.object({ edge: AtlasEdgeSchema, entity: AtlasNodeSchema });
const AtlasDossierStatementSchema = z.object({
  answer: z.string(),
  evidence: z.array(AtlasEvidenceSchema).default([]),
  label: z.string(),
  lifecycle_state: AtlasLifecycleStateSchema.nullable().optional(),
  predicate: z.string().nullable().optional(),
  qualifiers: z.record(z.string(), z.unknown()).default({}),
  state: z.enum(["known", "unknown", "not_researched", "source_unavailable", "chain_incomplete"]),
});
const AtlasDossierSectionSchema = z.object({
  key: z.enum([
    "summary",
    "identity_public_records",
    "ownership_control",
    "newsroom_people",
    "funding_government_awards",
    "advertising_sponsorship",
    "publishing_distribution",
    "evidence_conflicts_freshness_gaps",
  ]),
  statements: z.array(AtlasDossierStatementSchema).default([]),
  title: z.string(),
});
const AtlasEntityRecordSchema = z.object({
  confidence_tier: AtlasConfidenceTierSchema.nullable().optional(),
  connections: z.array(AtlasConnectionSchema),
  country_code: z.string().nullable().optional(),
  details: z.record(z.string(), z.unknown()),
  dossier_sections: z.array(AtlasDossierSectionSchema).default([]),
  entity_kind: z.string().nullable().optional(),
  entity_type: AtlasEntityTypeSchema,
  evidence: z.array(AtlasEvidenceSchema),
  id: z.string(),
  label: z.string(),
  last_verified_at: NullableDateSchema,
  profile_path: z.string().nullable().optional(),
  status: z.string().nullable().optional(),
  subtitle: z.string().nullable().optional(),
});
const AtlasFacetSchema = z.record(z.string(), z.number());
const AtlasIndexProfileSchema = z.object({
  description: z.string().nullable(),
  thumb_url: z.string().nullable(),
});
const AtlasIndexResponseSchema = z.object({
  facets: z.record(z.string(), AtlasFacetSchema),
  items: z.array(AtlasNodeSchema),
  next_cursor: z.string().nullable().optional(),
  profiles: z.record(z.string(), AtlasIndexProfileSchema).default({}),
  total: z.number().int().nonnegative(),
});
const EvidenceIngestRunSchema = z.object({
  accepted_count: z.number().int().nonnegative(),
  adapter: z.string(),
  adapter_version: z.string(),
  candidate_count: z.number().int().nonnegative(),
  claims_count: z.number().int().nonnegative(),
  completed_at: NullableDateSchema,
  documents_count: z.number().int().nonnegative(),
  failure: z.string().nullable().optional(),
  id: z.string(),
  missing_credentials: z.array(z.string()).default([]),
  network_mode: z.enum(["live", "offline", "disabled"]),
  observations_count: z.number().int().nonnegative(),
  retryable: z.boolean(),
  scope: z.record(z.string(), z.unknown()).default({}),
  snapshots_count: z.number().int().nonnegative(),
  started_at: AtlasDateSchema,
  status: z.enum(["running", "success", "partial", "failed", "blocked", "skipped"]),
});
const AtlasIngestStatusResponseSchema = z.object({
  freshness: z.enum(["fresh", "stale", "never", "running", "partial"]),
  has_retryable_failures: z.boolean(),
  last_success_at: NullableDateSchema,
  missing_credentials: z.array(z.string()).default([]),
  runs: z.array(EvidenceIngestRunSchema).default([]),
});
// `AtlasEntityRecord.details` is a loosely-typed bag (backend: `dict[str, Any]`).
// These schemas describe the Phase 3 ownership-context shapes that
// `atlas_entity.py` nests inside it (`ownership_chain`, `controls`,
// `siblings_via_owner`, `role_breakdown`, `external_ids`) and parse them
// Defensively rather than widening the base `details` contract.
const AtlasOwnershipChainHopSchema = z.object({
  claim_ids: z.array(z.string()).default([]),
  entity_id: z.string(),
  entity_type: AtlasEntityTypeSchema,
  evidence_count: z.number().int().nonnegative().default(0),
  label: z.string(),
  percentage: z.number().nullable().optional(),
  percentage_range: z.object({ lower: z.number(), upper: z.number() }).nullable().optional(),
  profile_path: z.string().nullable().optional(),
});
const AtlasControlsEntrySchema = z.object({
  claim_ids: z.array(z.string()).default([]),
  entity_id: z.string(),
  entity_type: AtlasEntityTypeSchema,
  evidence_count: z.number().int().nonnegative().default(0),
  label: z.string(),
  percentage: z.number().nullable().optional(),
  profile_path: z.string().nullable().optional(),
  relation_type: z.string().nullable().optional(),
});
const AtlasExternalIdSchema = z.object({
  scheme: z.string(),
  url: z.string().nullable().optional(),
  value: z.string(),
});
type AtlasOwnershipChainHop = z.infer<typeof AtlasOwnershipChainHopSchema>;
type AtlasControlsEntry = z.infer<typeof AtlasControlsEntrySchema>;

type AtlasExternalId = z.infer<typeof AtlasExternalIdSchema>;

// Phase 5's `funding_and_bias` details block (`atlas_entity._funding_and_
// Bias_block`): each field independently prefers an accepted evidence-spine
// Claim (origin="claim", carrying claim_ids/evidence) over the legacy
// SourceMetadata/Organization value (origin="legacy", no evidence) --
// Origin is undefined only when neither exists.
const AtlasFundingBiasFieldSchema = z.object({
  asserted_by: z.string().nullable().optional(),
  claim_ids: z.array(z.string()).default([]),
  evidence: z.array(AtlasEvidenceSchema).default([]),
  evidence_count: z.number().int().nonnegative().default(0),
  origin: z.enum(["claim", "legacy"]).nullable().optional(),
  source: z.string().nullable().optional(),
  value: z.string().nullable().optional(),
});
const AtlasFundingAndBiasSchema = z.object({
  bias_rating: AtlasFundingBiasFieldSchema,
  factual_reporting: AtlasFundingBiasFieldSchema,
  funding_type: AtlasFundingBiasFieldSchema,
});
const AtlasOwnershipCategorySchema = z
  .object({
    category: z.string(),
    owner_entity_id: z.string().nullable().optional(),
    owner_label: z.string().nullable().optional(),
    source: z.enum(["derived", "catalog"]),
    tier: z.enum(["verified", "cited"]).nullable().optional(),
  })
  .passthrough();
const AtlasRevenueStreamSchema = z
  .object({
    amount: z.number(),
    claim_id: z.string().nullable().optional(),
    evidence_class: z.string().nullable().optional(),
    share_pct: z.number(),
    stream: z.string(),
    tier: z.string(),
  })
  .passthrough();
const AtlasRevenueMixSchema = z
  .object({
    currency: z.string().nullable().optional(),
    period: z.string().nullable().optional(),
    streams: z.array(AtlasRevenueStreamSchema),
    total_revenue: z.number().nullable().optional(),
    unknown_share_pct: z.number().nullable().optional(),
  })
  .passthrough();

type AtlasOwnershipCategory = z.infer<typeof AtlasOwnershipCategorySchema>;
type AtlasRevenueMix = z.infer<typeof AtlasRevenueMixSchema>;

const parseOwnershipCategory = (
  details: Readonly<AtlasDetails>,
): AtlasOwnershipCategory | null => {
  const parsed = AtlasOwnershipCategorySchema.safeParse(details.ownership_category);
  if (parsed.success) {
    return parsed.data;
  }
  return null;
};
const parseRevenueMix = (details: Readonly<AtlasDetails>): AtlasRevenueMix | null => {
  const parsed = AtlasRevenueMixSchema.safeParse(details.revenue_mix);
  if (parsed.success) {
    return parsed.data;
  }
  return null;
};


type AtlasFundingAndBias = z.infer<typeof AtlasFundingAndBiasSchema>;
type AtlasDetails = z.output<typeof AtlasEntityRecordSchema>["details"];

const parseFundingAndBias = (details: Readonly<AtlasDetails>): AtlasFundingAndBias | null => {
  const raw = details.funding_and_bias;
  const parsed = AtlasFundingAndBiasSchema.safeParse(raw);
  if (parsed.success) {
    return parsed.data;
  }
  return null;
};

const parseArrayField = function parseArrayField<Schema extends z.ZodType<unknown>>(
  details: Readonly<AtlasDetails>,
  key: string,
  schema: Schema,
): z.output<Schema>[] {
  const raw = details[key];
  if (!Array.isArray(raw)) {
    return [];
  }
  return raw.flatMap((item) => {
    const parsed = schema.safeParse(item);
    if (parsed.success) {
      return [parsed.data];
    }
    return [];
  });
};

const parseOwnershipChain = (details: Readonly<AtlasDetails>): AtlasOwnershipChainHop[] =>
  parseArrayField(details, "ownership_chain", AtlasOwnershipChainHopSchema);

const parseControls = (details: Readonly<AtlasDetails>): AtlasControlsEntry[] =>
  parseArrayField(details, "controls", AtlasControlsEntrySchema);

const parseExternalIds = (details: Readonly<AtlasDetails>): AtlasExternalId[] =>
  parseArrayField(details, "external_ids", AtlasExternalIdSchema);

const parseRoleBreakdown = (details: Readonly<AtlasDetails>): Record<string, number> => {
  const raw = details.role_breakdown;
  const parsed = z.record(z.string(), z.unknown()).safeParse(raw);
  if (!parsed.success) {
    return {};
  }
  const numericEntries: [string, number][] = [];
  for (const [key, value] of Object.entries(parsed.data)) {
    const parsedValue = z.number().safeParse(value);
    if (parsedValue.success) {
      numericEntries.push([key, parsedValue.data]);
    }
  }
  return Object.fromEntries(numericEntries);
};

type DeepReadonly<Value> = Value extends readonly (infer Item)[]
  ? readonly DeepReadonly<Item>[]
  : Value extends object
  ? { readonly [Key in keyof Value]: DeepReadonly<Value[Key]> }
  : Value;

type AtlasEntityType = z.infer<typeof AtlasEntityTypeSchema>;
type AtlasRelationType = z.infer<typeof AtlasRelationTypeSchema>;

type AtlasNode = DeepReadonly<z.infer<typeof AtlasNodeSchema>>;
type AtlasEdge = DeepReadonly<z.infer<typeof AtlasEdgeSchema>>;
type AtlasGraphFilters = DeepReadonly<z.infer<typeof AtlasGraphFiltersSchema>>;
type AtlasGraphResponse = DeepReadonly<z.infer<typeof AtlasGraphResponseSchema>>;
type AtlasStatsResponse = DeepReadonly<z.infer<typeof AtlasStatsResponseSchema>>;
type AtlasSearchItem = DeepReadonly<z.infer<typeof AtlasSearchItemSchema>>;
type AtlasSearchResponse = DeepReadonly<z.infer<typeof AtlasSearchResponseSchema>>;
type AtlasEntityRecord = DeepReadonly<z.infer<typeof AtlasEntityRecordSchema>>;
type AtlasIndexResponse = DeepReadonly<z.infer<typeof AtlasIndexResponseSchema>>;
type AtlasIndexProfile = DeepReadonly<z.infer<typeof AtlasIndexProfileSchema>>;
type AtlasIngestStatusResponse = DeepReadonly<z.infer<typeof AtlasIngestStatusResponseSchema>>;

const AtlasMeasurementRecordSchema = z.object({
  algorithm_version: z.string(),
  created_at: AtlasDateSchema,
  id: z.string(),
  measurement_name: z.string(),
  result: z.record(z.string(), z.unknown()),
}),
  AtlasMeasurementsResponseSchema = z.object({
    measurements: z.array(AtlasMeasurementRecordSchema).default([]),
    source_name: z.string().nullable().optional(),
  });
type AtlasMeasurementsResponse = z.infer<typeof AtlasMeasurementsResponseSchema>;


const metricPercentage = (metric: Readonly<{ numerator: number; denominator: number }>): number => {
  if (metric.denominator <= 0) {
    return 0;
  }
  return Math.round((metric.numerator / metric.denominator) * 1000) / 10;
};

export {
  type AtlasEdge,
  type AtlasEntityRecord,
  AtlasEntityRecordSchema,
  type AtlasEntityType,
  type AtlasOwnershipCategory,
  type AtlasRevenueMix,
  type AtlasGraphFilters,
  AtlasGraphFiltersSchema,
  type AtlasGraphResponse,
  AtlasGraphResponseSchema,
  type AtlasIndexProfile,
  type AtlasIndexResponse,
  AtlasIndexResponseSchema,
  type AtlasIngestStatusResponse,
  AtlasIngestStatusResponseSchema,
  type AtlasMeasurementsResponse,
  AtlasMeasurementsResponseSchema,
  type AtlasNode,
  type AtlasOwnershipChainHop,
  type AtlasRelationType,
  type AtlasSearchItem,
  type AtlasSearchResponse,
  AtlasSearchResponseSchema,
  type AtlasStatsResponse,
  AtlasStatsResponseSchema,
  metricPercentage,
  parseControls,
  parseExternalIds,
  parseFundingAndBias,
  parseOwnershipCategory,
  parseRevenueMix,
  parseOwnershipChain,
  parseRoleBreakdown,
};

export {
  type FundingBiasAnalysisResponse,
  FundingBiasAnalysisResponseSchema,
  type FundingBiasStatistic,
} from "./funding-bias-schema";
