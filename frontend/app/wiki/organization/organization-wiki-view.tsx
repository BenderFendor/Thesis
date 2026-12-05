"use client";

import {
  parseControls,
  parseExternalIds,
  parseFundingAndBias,
  parseOwnershipCategory,
  parseOwnershipChain,
  parseRevenueMix,
  parseRoleBreakdown,
} from "@/features/intelligence-atlas/lib/atlas-schema";
import { fetchAtlasEntity } from "@/features/intelligence-atlas/lib/atlas-api";
import { fetchEntityFunders } from "@/lib/api";
import { useQuery } from "@tanstack/react-query";
import type { DeepReadonly } from "@/lib/deep-readonly";
import type {
  AtlasEntityRecord,
  OrganizationContentProps,
  OrganizationWikiViewProps,
} from "./organization-wiki-view-types";
import { RETRY_COUNT } from "./organization-wiki-view-types";
import { OrganizationLayout } from "./organization-wiki-view-parts";
import { OrganizationMain } from "./organization-wiki-main";
import {
  OrganizationErrorState,
  OrganizationLoadingState,
  OrganizationPageShell,
} from "./organization-wiki-shell";
import { OrganizationSidebar } from "./organization-wiki-view-sidebar";

const OrganizationContent = ({ data, funders, fundersError, fundersLoading }: DeepReadonly<OrganizationContentProps>) => {
  const chain = parseOwnershipChain(data.details),
    controls = parseControls(data.details),
    externalIds = parseExternalIds(data.details),
    fundingAndBias = parseFundingAndBias(data.details) ?? undefined,
    ownershipCategory = parseOwnershipCategory(data.details),
    revenueMix = parseRevenueMix(data.details),
    roleBreakdown = parseRoleBreakdown(data.details);

  return (
    <OrganizationPageShell contentClassName="flex-1 overflow-y-auto relative z-10 custom-scrollbar">
      <OrganizationLayout>
        <OrganizationSidebar data={data} externalIds={externalIds} roleBreakdown={roleBreakdown} />
        <OrganizationMain
          chain={chain}
          connections={data.connections}
          controls={controls}
          evidence={data.evidence}
          fundingAndBias={fundingAndBias}
          entityId={data.id}
          funders={funders}
          fundersError={fundersError}
          fundersLoading={fundersLoading}
          name={data.label}
          ownershipCategory={ownershipCategory}
          revenueMix={revenueMix}
        />
      </OrganizationLayout>
    </OrganizationPageShell>
  );
};

const OrganizationWikiView = ({ entityId, evidenceEntityId }: OrganizationWikiViewProps) => {
  const entityQuery = useQuery<AtlasEntityRecord>({
    enabled: Boolean(entityId),
    queryFn: () => fetchAtlasEntity(entityId),
    queryKey: ["atlas-entity", entityId],
    retry: RETRY_COUNT,
  });
  const fundersQuery = useQuery({
    enabled: entityQuery.data !== undefined,
    queryFn: () => fetchEntityFunders(evidenceEntityId),
    queryKey: ["atlas-entity-funders", evidenceEntityId],
    retry: RETRY_COUNT,
  });

  if (entityQuery.isLoading) {
    return <OrganizationLoadingState />;
  }

  const queryError = entityQuery.error ?? undefined;
  if (queryError !== undefined || entityQuery.data === undefined) {
    return <OrganizationErrorState error={queryError} />;
  }

  return (
    <OrganizationContent
      data={entityQuery.data}
      funders={fundersQuery.data}
      fundersError={fundersQuery.error}
      fundersLoading={fundersQuery.isLoading}
    />
  );
};

export { OrganizationWikiView };
