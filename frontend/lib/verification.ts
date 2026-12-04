/**
 * Verification API client
 *
 * Handles communication with the verification agent backend.
 */

import type { VerificationRequest, VerificationResult } from "@/lib/types/verification";
import type { DeepReadonly } from "@/lib/deep-readonly";
import { api } from "./api";
import { z } from "zod";

// --- API Functions ---

const VerificationSourceSchema = z
 .object({
  credibility_score: z.number(),
  domain: z.string(),
  excerpt: z.string().nullable().optional(),
  id: z.string(),
  published_at: z.string().nullable().optional(),
  source_type: z.enum([
   "wire",
   "newspaper",
   "magazine",
   "broadcast",
   "nonprofit",
   "fact_checker",
   "government",
   "academic",
   "blog",
   "social",
   "unknown",
  ]),
  title: z.string().nullable().optional(),
  url: z.string(),
 })
 .passthrough();

const VerifiedClaimSchema = z
 .object({
  claim_text: z.string(),
  footnotes: z.array(z.number().int()),
  id: z.string(),
  needs_recheck: z.boolean(),
  recheck_reason: z.string().nullable().optional(),
  related_sources: z.array(z.string()),
 })
 .passthrough();

const VerificationResultSchema = z
 .object({
  duration_ms: z.number(),
  error: z.string().nullable().optional(),
  generated_at: z.string().optional(),
  markdown_report: z.string(),
  query: z.string(),
  sources: z.record(z.string(), VerificationSourceSchema),
  total_claims: z.number().int().nonnegative(),
  verified_claims: z.array(VerifiedClaimSchema),
  with_related_sources: z.number().int().nonnegative(),
  without_related_sources: z.number().int().nonnegative(),
 })
 .passthrough();

/**
 * Verify claims from research output.
 * @param {DeepReadonly<VerificationRequest>} request Research output to verify.
 * @param {AbortSignal} [signal] Optional cancellation signal.
 * @returns {Promise<VerificationResult>} The verification result.
 */
const verifyResearch = async (
 request: DeepReadonly<VerificationRequest>,
 signal?: AbortSignal,
): Promise<VerificationResult> =>
 api("/api/verification/verify", VerificationResultSchema, {
  body: JSON.stringify(request),
  headers: { "Content-Type": "application/json" },
  method: "POST",
  signal,
 });

export { verifyResearch };
export type {
 SourceInfo,
 VerifiedClaim,
 VerificationResult,
} from "@/lib/types/verification";
