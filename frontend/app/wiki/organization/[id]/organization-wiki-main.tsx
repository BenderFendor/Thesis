"use client";

import { FundingBiasPanel } from "@/features/intelligence-atlas/funding-bias-panel";
import {
  EntityFundersPanel,
  OwnershipCategoryPanel,
  RevenueMixPanel,
} from "@/features/intelligence-atlas/evidence-panels";
import { EntityProfileHeader } from "@/features/wiki/ui/entity-profile-header";
import { NotYetResearched, Panel } from "@/features/wiki/ui/wiki-primitives";
import type { DeepReadonly } from "@/lib/deep-readonly";
import { hasText } from "@/lib/utils";
import type { FundingAndBiasSectionProps, OrganizationMainProps } from "./organization-wiki-view-types";
import { EMPTY_COUNT, SINGLE_ITEM_COUNT } from "./organization-wiki-view-types";
import {
  ConnectionsPanel,
  ControlsPanel,
  EvidencePanel,
  OwnershipPanel,
} from "./organization-wiki-view-parts";

// The organization page's main column: profile, then funding and ownership context and the
// evidence relationship panels. A section with nothing recorded is left out, and when nothing at
// all is recorded one "not yet researched" line stands in for every section.

type ContextProps = Pick<
  OrganizationMainProps,
  "fundersError" | "fundersLoading" | "funders" | "fundingAndBias" | "ownershipCategory" | "revenueMix"
>;
type RelationshipPanelsProps = Pick<
  OrganizationMainProps,
  "chain" | "connections" | "controls" | "entityId" | "evidence" | "name"
>;

const hasFundingRecord = (block: DeepReadonly<OrganizationMainProps["fundingAndBias"]>): boolean =>
  block !== undefined &&
  [block.bias_rating, block.factual_reporting, block.funding_type].some((field) => hasText(field.value));

/**
 * Funders are shown while loading, on error, or when anything, even an unavailable check, came back.
 * @param {DeepReadonly<ContextProps>} props The funders query state.
 * @returns {boolean} Whether the funders panel has something to say.
 */
const showsFunders = (props: DeepReadonly<ContextProps>): boolean =>
  props.fundersLoading ||
  props.fundersError !== null ||
  (props.funders !== undefined &&
    (props.funders.funders.length > EMPTY_COUNT || props.funders.unavailable.length > EMPTY_COUNT));

const hasContext = (props: DeepReadonly<ContextProps>): boolean =>
  hasFundingRecord(props.fundingAndBias) ||
  props.ownershipCategory !== null ||
  props.revenueMix !== null ||
  showsFunders(props);

const hasRelationships = (props: DeepReadonly<RelationshipPanelsProps>): boolean =>
  props.chain.length > SINGLE_ITEM_COUNT ||
  props.controls.length > EMPTY_COUNT ||
  props.connections.length > EMPTY_COUNT ||
  props.evidence.length > EMPTY_COUNT;

const FundingAndBiasSection = ({ block }: FundingAndBiasSectionProps) => {
  if (block === undefined || !hasFundingRecord(block)) {
    return null;
  }

  return (
    <Panel title="Funding & Bias" eyebrow="Funding type beside cited bias/factuality ratings">
      <div className="rounded-2xl border border-white/5 bg-black/20 p-5">
        <FundingBiasPanel block={block} />
      </div>
    </Panel>
  );
};

const FundersSection = (props: DeepReadonly<ContextProps>) => {
  if (!showsFunders(props)) {
    return null;
  }
  return <EntityFundersPanel data={props.funders} error={props.fundersError} isLoading={props.fundersLoading} />;
};

const OptionalCategory = ({ ownershipCategory }: DeepReadonly<Pick<OrganizationMainProps, "ownershipCategory">>) => {
  if (ownershipCategory === null) {
    return null;
  }
  return <OwnershipCategoryPanel category={ownershipCategory} />;
};

const OptionalRevenueMix = ({ mix }: DeepReadonly<{ mix: OrganizationMainProps["revenueMix"] }>) => {
  if (mix === null) {
    return null;
  }
  return <RevenueMixPanel mix={mix} />;
};

const ContextPanels = (props: DeepReadonly<ContextProps>) => (
  <>
    <FundingAndBiasSection block={props.fundingAndBias} />
    <OptionalCategory ownershipCategory={props.ownershipCategory} />
    <OptionalRevenueMix mix={props.revenueMix} />
    <FundersSection
      funders={props.funders}
      fundersError={props.fundersError}
      fundersLoading={props.fundersLoading}
      fundingAndBias={props.fundingAndBias}
      ownershipCategory={props.ownershipCategory}
      revenueMix={props.revenueMix}
    />
  </>
);

const RelationshipPanels = (props: DeepReadonly<RelationshipPanelsProps>) => (
  <>
    <OwnershipPanel chain={props.chain} currentEntityId={props.entityId} />
    <ControlsPanel controls={props.controls} />
    <ConnectionsPanel connections={props.connections} />
    <EvidencePanel evidence={props.evidence} />
  </>
);

const Findings = (props: DeepReadonly<OrganizationMainProps>) => {
  if (!hasContext(props) && !hasRelationships(props)) {
    return <NotYetResearched subject={props.name} />;
  }
  return (
    <>
      <ContextPanels
        funders={props.funders}
        fundersError={props.fundersError}
        fundersLoading={props.fundersLoading}
        fundingAndBias={props.fundingAndBias}
        ownershipCategory={props.ownershipCategory}
        revenueMix={props.revenueMix}
      />
      <RelationshipPanels
        chain={props.chain}
        connections={props.connections}
        controls={props.controls}
        entityId={props.entityId}
        evidence={props.evidence}
        name={props.name}
      />
    </>
  );
};

const OrganizationMain = (props: DeepReadonly<OrganizationMainProps>) => (
  <section className="space-y-5">
    <EntityProfileHeader entityId={props.entityId} name={props.name} />
    <Findings
      chain={props.chain}
      connections={props.connections}
      controls={props.controls}
      entityId={props.entityId}
      evidence={props.evidence}
      funders={props.funders}
      fundersError={props.fundersError}
      fundersLoading={props.fundersLoading}
      fundingAndBias={props.fundingAndBias}
      name={props.name}
      ownershipCategory={props.ownershipCategory}
      revenueMix={props.revenueMix}
    />
  </section>
);

export { OrganizationMain };
