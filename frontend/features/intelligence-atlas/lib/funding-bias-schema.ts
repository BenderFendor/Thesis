import { z } from "zod";
import { AtlasDateSchema, NullableDateSchema } from "./atlas-date-schema";
// `GET /api/wiki/atlas/analysis/funding-bias` -- the catalog-wide,
// Pre-registered funding-type x bias-rating correlation (Phase 5 Part B).
const FundingBiasSpecificationSchema = z
  .object({
    algorithm_version: z.string().optional(),
    interpretation_bands: z.record(z.string(), z.string()).default({}),
    limitations: z.array(z.string()).default([]),
    measure: z.string().optional(),
    population: z.string().optional(),
    predicates_consulted: z.array(z.string()).default([]),
  })
  .passthrough();
const FundingBiasMethodologySchema = z.object({
  deviations: z.array(z.unknown()).default([]),
  locked_at: AtlasDateSchema,
  preregistration_id: z.string(),
  specification: FundingBiasSpecificationSchema,
  title: z.string(),
});
const FundingBiasRowSchema = z.array(z.number().int());
const FundingBiasStatisticSchema = z.object({
  chi_square: z.number().nullable().optional(),
  cols: z.array(z.string()),
  cramers_v: z.number().nullable().optional(),
  degrees_of_freedom: z.number().int().nullable().optional(),
  interpretation: z.string().nullable().optional(),
  "n": z.number().int().nonnegative(),
  note: z.string().nullable().optional(),
  rows: z.array(z.string()),
  table: z.array(FundingBiasRowSchema),
});
const FundingBiasMergeSchema = z.object({
  axis: z.string(),
  from: z.array(z.string()),
  into: z.string(),
});
const FundingBiasInputTiersSchema = z.record(z.string(), z.number().int().nonnegative());
const FundingBiasSecondaryStatisticSchema = z.object({
  adequate: z.boolean().nullable().optional(),
  axis: z.string(),
  chi_square: z.number().nullable().optional(),
  cols: z.array(z.string()),
  cramers_v: z.number().nullable().optional(),
  degrees_of_freedom: z.number().int().nullable().optional(),
  input_tiers: FundingBiasInputTiersSchema.optional(),
  interpretation: z.string().nullable().optional(),
  merges: z.array(FundingBiasMergeSchema).optional(),
  "n": z.number().int().nonnegative(),
  note: z.string().nullable().optional(),
  rows: z.array(z.string()),
  table: z.array(FundingBiasRowSchema),
});

const FundingBiasAnalysisResponseSchema = z.object({
  adequate: z.boolean().nullable().optional(),
  algorithm_version: z.string().nullable().optional(),
  available: z.boolean().default(false),
  computed_at: NullableDateSchema,
  excluded_without_ownership_category: z.number().int().nonnegative().nullable().optional(),
  input_tiers: FundingBiasInputTiersSchema.optional(),
  merges: z.array(FundingBiasMergeSchema).optional(),
  methodology: FundingBiasMethodologySchema.nullable().optional(),
  population_size: z.number().int().nonnegative().default(0),
  secondary: FundingBiasSecondaryStatisticSchema.nullable().optional(),
  statistic: FundingBiasStatisticSchema.nullable().optional(),
  trace_id: z.string().nullable().optional(),
  validation_card_skip_reason: z.string().nullable().optional(),
});

type FundingBiasStatistic = z.infer<typeof FundingBiasStatisticSchema>;
type FundingBiasAnalysisResponse = z.infer<typeof FundingBiasAnalysisResponseSchema>;

export { FundingBiasAnalysisResponseSchema };
export type { FundingBiasAnalysisResponse, FundingBiasStatistic };
