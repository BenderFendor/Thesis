import type { components as OpenApiComponents } from "@/lib/generated/openapi";

type VerificationRequestSchema = OpenApiComponents["schemas"]["VerificationRequest"];
type VerificationResultSchema = OpenApiComponents["schemas"]["VerificationResult"];
type VerifiedClaimSchema = OpenApiComponents["schemas"]["VerifiedClaim"];

type SourceInfo = Omit<
  OpenApiComponents["schemas"]["app__models__verification__SourceInfo"],
  "supports_claim"
>;

interface VerifiedClaim extends Omit<
  VerifiedClaimSchema,
  | "confidence"
  | "confidence_level"
  | "conflicting_sources"
  | "footnotes"
  | "related_sources"
  | "supporting_sources"
> {
  related_sources: string[];
  footnotes: number[];
}

interface VerificationResult extends Omit<
  VerificationResultSchema,
  | "overall_confidence"
  | "overall_confidence_level"
  | "sources"
  | "total_claims"
  | "verified_claims"
  | "with_related_sources"
  | "without_related_sources"
> {
  total_claims: number;
  with_related_sources: number;
  without_related_sources: number;
  verified_claims: VerifiedClaim[];
  sources: Record<string, SourceInfo>;
}

interface VerificationRequest extends Omit<
  VerificationRequestSchema,
  "main_answer" | "previous_claims"
> {
  main_answer: string;
  previous_claims?: VerifiedClaim[];
}

export type { SourceInfo, VerifiedClaim, VerificationResult, VerificationRequest };
