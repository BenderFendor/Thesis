"use client";

import { useCallback, useState } from "react";
import type { ReactElement } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  fetchBylines,
  fetchEntityFunders,
  fetchSourceDisclosureSignals,
  fetchWikiSource,
  triggerWikiIndex,
} from "@/lib/api";
import type { BylineCard, WikiIndexJobStatus } from "@/lib/api";
import { WikiIndexJobStatusNotice } from "@/components/wiki-index-job-status";
import type { WikiIndexQueuedJob } from "@/components/wiki-index-job-status";
import { fetchAtlasEntity, searchAtlas } from "@/features/intelligence-atlas/lib/atlas-api";
import {
  getAverageScore,
  getFundingAndBias,
  getOwnershipChain,
  useEmbeddedFlag,
} from "./source-wiki-helpers";
import {
  parseOwnershipCategory,
  parseRevenueMix,
} from "@/features/intelligence-atlas/lib/atlas-schema";
import { renderSourceWikiContent } from "./source-wiki-shell";
import type { ReadonlySourceProfile, SourceWikiResearch, SourceWikiViewProps } from "./source-wiki-types";

const SOURCE_BYLINE_LIMIT = 200;

const useSourceProfile = (sourceName: string) => {
  const { data, error, isLoading, refetch } = useQuery<ReadonlySourceProfile>({
    queryFn: () => fetchWikiSource(sourceName),
    queryKey: ["wiki-source", sourceName],
    retry: 1,
  });
  const { data: atlasSearch } = useQuery({
    enabled: sourceName.length > 0,
    queryFn: () => searchAtlas(sourceName),
    queryKey: ["wiki-source-atlas-search", sourceName],
    retry: 1,
  });
  const outletEntityId = atlasSearch?.outlets.find(
    (item) => item.label.toLowerCase() === sourceName.toLowerCase(),
  )?.id;
  const { data: outletAtlasEntity } = useQuery({
    enabled: outletEntityId !== undefined,
    queryFn: () => fetchAtlasEntity(outletEntityId ?? ""),
    queryKey: ["wiki-source-atlas-entity", outletEntityId],
    retry: 1,
  });
  return { data, error, isLoading, outletAtlasEntity, outletEntityId, refetch };
};

const useSourceBylines = (sourceName: string) => useQuery<BylineCard[]>({
  enabled: sourceName.length > 0,
  queryFn: () => fetchBylines({
    include_collective: true,
    limit: SOURCE_BYLINE_LIMIT,
    outlet: sourceName,
  }),
  queryKey: ["wiki-source-bylines", sourceName, SOURCE_BYLINE_LIMIT],
  retry: 1,
});

const useSourceDisclosure = (sourceName: string) => useQuery({
  enabled: sourceName.length > 0,
  queryFn: () => fetchSourceDisclosureSignals(sourceName),
  queryKey: ["wiki-source-disclosure", sourceName],
  retry: 1,
});

const useSourceFunders = (outletEntityId: string | undefined) => useQuery({
  enabled: outletEntityId !== undefined,
  queryFn: () => fetchEntityFunders(outletEntityId ?? ""),
  queryKey: ["wiki-outlet-funders", outletEntityId],
  retry: 1,
});

const useSourceResearch = (
  sourceName: string,
  outletEntityId: string | undefined,
  outletAtlasEntity: Awaited<ReturnType<typeof fetchAtlasEntity>> | undefined,
): SourceWikiResearch => {
  const bylinesQuery = useSourceBylines(sourceName);
  const disclosureQuery = useSourceDisclosure(sourceName);
  const fundersQuery = useSourceFunders(outletEntityId);
  return {
    bylines: bylinesQuery.data,
    bylinesError: bylinesQuery.error,
    bylinesLoading: bylinesQuery.isLoading,
    disclosure: disclosureQuery.data,
    disclosureError: disclosureQuery.error,
    disclosureLoading: disclosureQuery.isLoading,
    entityFunders: fundersQuery.data,
    entityFundersError: fundersQuery.error,
    entityFundersLoading: fundersQuery.isLoading,
    ownershipCategory: parseOwnershipCategory(outletAtlasEntity?.details ?? {}),
    revenueMix: parseRevenueMix(outletAtlasEntity?.details ?? {}),
  };
};

const useSourceIndexing = (sourceName: string, refetch: () => Promise<Readonly<{ isError: boolean }>>) => {
  const queryClient = useQueryClient();
  const [queuedJob, setQueuedJob] = useState<WikiIndexQueuedJob | null>(null);
  const [jobStatus, setJobStatus] = useState<WikiIndexJobStatus | null>(null);
  const indexMutation = useMutation({
    mutationFn: () => triggerWikiIndex(sourceName),
    onSuccess: (job) => {
      setQueuedJob(job);
      setJobStatus(null);
      void queryClient.invalidateQueries({ queryKey: ["wiki-index-status"] });
    },
  });
  const { mutate: mutateIndex } = indexMutation;
  const handleIndex = useCallback(() => {
    setQueuedJob(null);
    setJobStatus(null);
    mutateIndex();
  }, [mutateIndex]);
  const handleIndexFinished = useCallback(() => {
    void refetch();
    void queryClient.invalidateQueries({ queryKey: ["wiki-source-bylines", sourceName] });
    void queryClient.invalidateQueries({ queryKey: ["wiki-source-disclosure", sourceName] });
  }, [queryClient, refetch, sourceName]);
  const indexing = indexMutation.isPending || jobStatus?.status === "queued" || jobStatus?.status === "running";
  return {
    error: indexMutation.error,
    handleIndex,
    handleIndexFinished,
    indexing,
    queuedJob,
    setJobStatus,
  };
};

const SourceWikiStatusNotice = (props: Readonly<{
  error: unknown;
  onFinished: (job: WikiIndexJobStatus) => void;
  onJobUpdate: (job: WikiIndexJobStatus) => void;
  queuedJob: WikiIndexQueuedJob | null;
}>) => {
  const hasError = props.error instanceof Error;
  if (props.queuedJob === null && !hasError) {
    return null;
  }
  return (
    <div className="fixed bottom-4 right-4 z-50 max-w-lg">
      {hasError && (
        <p className="rounded-lg border border-red-400/20 bg-red-950/90 p-3 text-sm text-red-100" role="alert">
          Could not queue source indexing: {props.error.message}
        </p>
      )}
      <WikiIndexJobStatusNotice
        onFinished={props.onFinished}
        onJobUpdate={props.onJobUpdate}
        queued={props.queuedJob}
      />
    </div>
  );
};

const SourceWikiView = (props: SourceWikiViewProps): ReactElement | null => {
  const embedded = useEmbeddedFlag();
  const sourceProfile = useSourceProfile(props.sourceName);
  const research = useSourceResearch(
    props.sourceName,
    sourceProfile.outletEntityId,
    sourceProfile.outletAtlasEntity,
  );
  const indexing = useSourceIndexing(props.sourceName, sourceProfile.refetch);
  const { setJobStatus: handleJobUpdate } = indexing;
  const sourceContent = renderSourceWikiContent({
    avgScore: getAverageScore(sourceProfile.data?.analysis_axes),
    data: sourceProfile.data,
    embedded,
    error: sourceProfile.error,
    fundingAndBias: getFundingAndBias(sourceProfile.outletAtlasEntity),
    indexing: indexing.indexing,
    isLoading: sourceProfile.isLoading,
    onIndex: indexing.handleIndex,
    outletEntityId: sourceProfile.outletEntityId,
    ownershipChain: getOwnershipChain(sourceProfile.outletAtlasEntity),
    research,
  });

  return (
    <>
      {sourceContent}
      <SourceWikiStatusNotice
        error={indexing.error}
        onFinished={indexing.handleIndexFinished}
        onJobUpdate={handleJobUpdate}
        queuedJob={indexing.queuedJob}
      />
    </>
  );
};

export { SourceWikiView };
