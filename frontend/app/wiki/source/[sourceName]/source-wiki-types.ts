import type {
  BylineCard,
  EntityFundersResponse,
  fetchSourceDisclosureSignals,
  SourceLedger,
  SourceLedgerMetric,
  WikiAnalysisAxis,
  WikiSourceProfile,
} from "@/lib/api";
import type { DeepReadonly as DeepReadonlyType } from "@/lib/deep-readonly";
import type {
  AtlasOwnershipCategory,
  AtlasRevenueMix,
  parseFundingAndBias,
  parseOwnershipChain,
} from "@/features/intelligence-atlas/lib/atlas-schema";

type DeepReadonly<Value> = DeepReadonlyType<Value>;
type SourceDisclosureResponse = Awaited<ReturnType<typeof fetchSourceDisclosureSignals>>;

type ReadonlyAnalysisAxis = DeepReadonly<WikiAnalysisAxis>;
type ReadonlyFundingAndBias = DeepReadonly<ReturnType<typeof parseFundingAndBias>>;
type ReadonlyOwnershipChain = DeepReadonly<ReturnType<typeof parseOwnershipChain>>;
type ReadonlySourceLedger = DeepReadonly<SourceLedger>;
type ReadonlySourceLedgerMetric = DeepReadonly<SourceLedgerMetric>;
type ReadonlySourceProfile = DeepReadonly<WikiSourceProfile>;
type ReadonlyBylineCard = DeepReadonly<BylineCard>;
type ReadonlySourceDisclosure = DeepReadonly<SourceDisclosureResponse>;
type ReadonlyEntityFunders = DeepReadonly<EntityFundersResponse>;
type ReadonlyOwnershipCategory = DeepReadonly<AtlasOwnershipCategory>;
type ReadonlyRevenueMix = DeepReadonly<AtlasRevenueMix>;
type SourceWikiResearch = DeepReadonly<{
  bylines: readonly BylineCard[] | undefined;
  bylinesError: Error | null;
  bylinesLoading: boolean;
  disclosure: SourceDisclosureResponse | undefined;
  disclosureError: Error | null;
  disclosureLoading: boolean;
  entityFunders: EntityFundersResponse | undefined;
  entityFundersError: Error | null;
  entityFundersLoading: boolean;
  ownershipCategory: AtlasOwnershipCategory | null;
  revenueMix: AtlasRevenueMix | null;
}>;
type SourceWikiViewProps = Readonly<{ sourceName: string }>;

export type {
  DeepReadonly,
  ReadonlyAnalysisAxis,
  ReadonlyFundingAndBias,
  ReadonlyOwnershipChain,
  ReadonlySourceLedger,
  ReadonlySourceLedgerMetric,
  ReadonlySourceProfile,
  ReadonlyBylineCard,
  ReadonlyEntityFunders,
  ReadonlyOwnershipCategory,
  ReadonlyRevenueMix,
  ReadonlySourceDisclosure,
  SourceWikiResearch,
  SourceWikiViewProps,
};
