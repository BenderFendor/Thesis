import { z } from "zod";
import { ApiJsonValueSchema } from "./response-schemas";
import { api, query } from "./client";

const ReviewCountSchema = z.object({
  count: z.number().int().nonnegative(),
  kind: z.string(),
  status: z.string(),
});

const ReviewSummarySchema = z.object({
  counts: z.array(ReviewCountSchema),
  operator_configured: z.boolean(),
});

const ReviewItemSchema = z.object({
  failed_gates: z.array(z.string()),
  id: z.number().int(),
  impact: z.number(),
  kind: z.string(),
  payload: z.record(z.string(), ApiJsonValueSchema),
  policy_failure: z.string().nullable(),
  subject_key: z.string(),
});

const ReviewItemsSchema = z.object({
  has_more: z.boolean(),
  items: z.array(ReviewItemSchema),
  kind: z.string(),
  next_offset: z.number().int().nonnegative().nullable(),
});

const ReviewDecisionSchema = z.object({
  claim_id: z.string().nullable().optional(),
  id: z.number().int(),
  materialized: z.boolean().nullable().optional(),
  policy_failure: z.string().nullable().optional(),
  relationship_id: z.string().nullable().optional(),
  reviewer: z.string(),
  status: z.enum(["accepted", "rejected", "unsure"]),
});

type ReviewSummary = z.infer<typeof ReviewSummarySchema>;
type ReviewItem = z.infer<typeof ReviewItemSchema>;
type ReviewItems = z.infer<typeof ReviewItemsSchema>;
type ReviewDecision = z.infer<typeof ReviewDecisionSchema>;

const fetchReviewSummary = (): Promise<ReviewSummary> =>
  api("/api/review/summary", ReviewSummarySchema);

const fetchReviewItems = (
  kind: string,
  options: Readonly<{ limit?: number; offset?: number }> = {},
): Promise<ReviewItems> =>
  api(
    `/api/review/items${query({ kind, limit: options.limit ?? 50, offset: options.offset ?? 0 })}`,
    ReviewItemsSchema,
  );

const decideReviewItem = (
  id: number,
  decision: Readonly<{ choice?: string; status: ReviewDecision["status"] }>,
): Promise<ReviewDecision> =>
  api(`/api/review/items/${id}/decision`, ReviewDecisionSchema, {
    body: JSON.stringify(decision),
    headers: { "Content-Type": "application/json" },
    method: "POST",
  });
const ReviewEvidenceSourceClassSchema = z.enum([
  "government_record",
  "registry_filing",
  "court_record",
  "audited_statement",
  "own_site",
  "article_structured_data",
  "third_party_assessment",
]);
type ReviewEvidenceSourceClass = z.infer<typeof ReviewEvidenceSourceClassSchema>;

const EvidenceAttachmentSchema = z.object({
  claim_id: z.string(),
  final_url: z.string(),
  id: z.number().int(),
  materialized: z.boolean(),
  observation_id: z.string(),
  policy_failure: z.string().nullable(),
  sha256: z.string(),
  snapshot_id: z.string(),
  source_class: ReviewEvidenceSourceClassSchema,
  source_url: z.string(),
  status: z.literal("captured"),
});

type EvidenceAttachment = z.infer<typeof EvidenceAttachmentSchema>;

const attachReviewEvidence = (
  id: number,
  evidence: Readonly<{
    excerpt: string;
    source_class: ReviewEvidenceSourceClass;
    url: string;
  }>,
): Promise<EvidenceAttachment> =>
  api(`/api/review/items/${id}/evidence`, EvidenceAttachmentSchema, {
    body: JSON.stringify(evidence),
    headers: { "Content-Type": "application/json" },
    method: "POST",
  });

const DisclosureUnavailableSchema = z.object({
  kind: z.string(),
  reason: z.string(),
});

const DisclosureSignalSchema = z.object({
  chain_depth: z.number().int().nonnegative(),
  denominator: z.number().int().nonnegative(),
  end: z.number().int().nonnegative(),
  entity_id: z.string(),
  entity_name: z.string(),
  evidence_source: z.string(),
  excerpt: z.string(),
  kind: z.enum(["owner_overlap", "funder_overlap", "foreign_principal", "country_context"]),
  occurrences: z.number().int().nonnegative(),
  source_url: z.string().nullable(),
  start: z.number().int().nonnegative(),
  tier: z.enum(["verified", "cited", "context"]),
  ultimate_owner: z.boolean(),
});

const DisclosureResponseSchema = z.object({
  outlet_entity_id: z.string().nullable().optional(),
  owners_checked: z.number().int().nonnegative(),
  signals: z.array(DisclosureSignalSchema),
  source: z.string(),
  unavailable: z.array(DisclosureUnavailableSchema),
});

const SourceDisclosureSignalSchema = z.object({
  article_id: z.number().int(),
  signal: DisclosureSignalSchema,
  title: z.string(),
  url: z.string(),
});

const SourceDisclosureResponseSchema = z.object({
  sampled_articles: z.number().int().nonnegative(),
  signals: z.array(SourceDisclosureSignalSchema),
  source: z.string(),
  unavailable: z.array(DisclosureUnavailableSchema),
});

const FundingEvidenceSchema = z.object({
  excerpt: z.string().nullable(),
  locator: z.record(z.string(), z.unknown()),
  sha256: z.string(),
  snapshot_id: z.string(),
  source_class: z.string(),
  source_url: z.string(),
});

const FunderSchema = z.object({
  accepted: z.boolean(),
  amount: z.number().nullable(),
  claim_id: z.string(),
  currency: z.string().nullable(),
  entity_id: z.string(),
  entity_name: z.string(),
  evidence: z.array(FundingEvidenceSchema),
  period: z.string().nullable(),
  purpose: z.string().nullable(),
  tier: z.enum(["verified", "cited", "reported"]),
});

const EntityFundersResponseSchema = z.object({
  entity_id: z.string(),
  entity_name: z.string(),
  funders: z.array(FunderSchema),
  unavailable: z.array(DisclosureUnavailableSchema),
});

type DisclosureSignal = z.infer<typeof DisclosureSignalSchema>;
type DisclosureResponse = z.infer<typeof DisclosureResponseSchema>;
type SourceDisclosureResponse = z.infer<typeof SourceDisclosureResponseSchema>;
type EntityFundersResponse = z.infer<typeof EntityFundersResponseSchema>;

const fetchSourceDisclosureSignals = (
  sourceName: string,
  limit = 20,
): Promise<SourceDisclosureResponse> =>
  api(
    `/api/wiki/sources/${encodeURIComponent(sourceName)}/disclosure-signals${query({ limit })}`,
    SourceDisclosureResponseSchema,
  );

const fetchEntityFunders = (entityId: string): Promise<EntityFundersResponse> =>
  api(
    `/api/wiki/disclosure-signals/funders${query({ entity_id: entityId })}`,
    EntityFundersResponseSchema,
  );

const fetchArticleDisclosureSignals = (
  request: Readonly<{ source: string; text: string }>,
): Promise<DisclosureResponse> =>
  api("/api/wiki/disclosure-signals", DisclosureResponseSchema, {
    body: JSON.stringify(request),
    headers: { "Content-Type": "application/json" },
    method: "POST",
  });

export {
  attachReviewEvidence,
  decideReviewItem,
  fetchArticleDisclosureSignals,
  fetchEntityFunders,
  fetchReviewItems,
  fetchReviewSummary,
  fetchSourceDisclosureSignals,
};
export type {
  DisclosureResponse,
  DisclosureSignal,
  EntityFundersResponse,
  EvidenceAttachment,
  ReviewDecision,
  ReviewEvidenceSourceClass,
  ReviewItem,
  ReviewItems,
  ReviewSummary,
};
