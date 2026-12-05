import { useMemo } from "react";
import type { ReactElement } from "react";
import { WikiCitationPanel } from "@/features/wiki/ui/wiki-citation-panel";
import { FundingBiasPanel } from "@/features/intelligence-atlas/funding-bias-panel";
import { OwnershipChain } from "@/features/intelligence-atlas/ownership-chain";
import { DisclosureSignalsPanel } from "@/features/intelligence-atlas/evidence-panels";
import { Panel } from "@/features/wiki/ui/wiki-primitives";
import { SourcePolicyTransparencyPanel } from "./source-wiki-policy-panels";
import type {
  DeepReadonly,
  ReadonlyFundingAndBias,
  ReadonlyOwnershipChain,
  ReadonlySourceProfile,
  SourceWikiResearch,
} from "./source-wiki-types";

type SourceWikiCitations = ReadonlySourceProfile["citations"];

const FundingBiasBlock = (
  props: DeepReadonly<{ fundingAndBias: NonNullable<ReadonlyFundingAndBias> }>,
): ReactElement => (
  <Panel title="Funding & Bias" eyebrow="Funding type beside cited bias/factuality ratings">
    <div className="rounded-2xl bg-black/20 border border-white/5 p-5">
      <FundingBiasPanel block={props.fundingAndBias} />
    </div>
  </Panel>
);

const OwnershipChainBlock = (
  props: DeepReadonly<{
    ownershipChain: ReadonlyOwnershipChain;
    outletEntityId: string;
  }>,
): ReactElement => (
  <Panel
    title="Ownership Chain"
    eyebrow="Evidence-backed ownership, from this outlet to its ultimate owner"
  >
    <div className="rounded-2xl bg-black/20 border border-white/5 p-5">
      <OwnershipChain chain={props.ownershipChain} currentEntityId={props.outletEntityId} />
    </div>
  </Panel>
);

const SourceDisclosureBlock = (
  props: DeepReadonly<{ research: SourceWikiResearch }>,
): ReactElement => {
  const disclosure = props.research.disclosure;
  const signals = useMemo(
    () => disclosure?.signals.map((item) => ({
      articleTitle: item.title,
      articleUrl: item.url,
      signal: item.signal,
    })) ?? [],
    [disclosure?.signals],
  );
  return (
    <>
      {props.research.disclosureLoading && (
        <output className="text-xs text-muted-foreground">Checking disclosure signals…</output>
      )}
      {disclosure !== undefined && (
        <DisclosureSignalsPanel
          sampledArticles={disclosure.sampled_articles}
          signals={signals}
          source={disclosure.source}
          unavailable={disclosure.unavailable}
        />
      )}
      {props.research.disclosureError !== null && (
        <output className="text-xs text-muted-foreground">
          Disclosure checks unavailable: {props.research.disclosureError.message}
        </output>
      )}
    </>
  );
};

const SourceCitationsPanel = (props: Readonly<{ citations: SourceWikiCitations }>): ReactElement => (
  <WikiCitationPanel citations={props.citations} />
);

const SourcePolicyTransparencyBlock = (
  props: DeepReadonly<{ data: ReadonlySourceProfile }>,
): ReactElement => (
  <SourcePolicyTransparencyPanel summary={props.data.policy_transparency} />
);

export {
  FundingBiasBlock,
  OwnershipChainBlock,
  SourceCitationsPanel,
  SourceDisclosureBlock,
  SourcePolicyTransparencyBlock,
};
