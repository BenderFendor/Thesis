"use client";
import type { ReactElement } from "react";
import { hasText } from "@/lib/utils";

import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  fetchCacheStatus,
  fetchSourceStats,
  fetchWikiIndexStatus,
  fetchWikiSource,
} from "@/lib/api";

import { useQuery, useQueryClient } from "@tanstack/react-query";
import { SourceIntelligenceOperations } from "@/app/wiki/ownership/source-intelligence-operations";
import type { WikiSourceProfile } from "@/lib/api";
import { useCallback, useMemo } from "react";
import workspaceSupport from "@/app/wiki/ownership/source-intelligence-support";

type WorkspaceTab = (typeof workspaceSupport.tabs)[number]["id"];
const WORKSPACE_TABS = workspaceSupport.tabs;
type SourceStats = Awaited<ReturnType<typeof fetchSourceStats>>;
const EMPTY_SOURCE_STATS: SourceStats = [];

interface AtlasOperationsSheetProps {
  readonly open: boolean;
  readonly onOpenChange: (open: boolean) => void;
  readonly activeTab: WorkspaceTab;
  readonly onTabChange: (tab: WorkspaceTab) => void;
  readonly selectedSourceName: string | null;
}

const useAtlasOperationsQueries = (open: boolean, selectedSourceName: string | null) => {
  const sourceStatsQuery = useQuery({
    enabled: open,
    queryFn: fetchSourceStats,
    queryKey: ["debug-source-stats-summary"],
    retry: 1,
  });
  const cacheStatusQuery = useQuery({
    enabled: open,
    queryFn: fetchCacheStatus,
    queryKey: ["debug-cache-status-summary"],
    retry: 1,
  });
  const indexStatusQuery = useQuery({
    enabled: open,
    queryFn: () => fetchWikiIndexStatus(),
    queryKey: ["wiki-index-status"],
    refetchInterval: (query) => {
      if (query.state.data?.jobs.some((job) => job.status === "queued" || job.status === "running") === true) {
        return 2000;
      }
      return false;
    },
    retry: 1,
  });
  const sourceProfileQuery = useQuery<WikiSourceProfile>({
    enabled: open && hasText(selectedSourceName),
    queryFn: () => {
      if (!hasText(selectedSourceName)) {
        throw new Error("A source name is required to fetch its profile.");
      }
      return fetchWikiSource(selectedSourceName);
    },
    queryKey: ["wiki-source-profile", selectedSourceName],
    retry: 1,
  });
  return { cacheStatusQuery, indexStatusQuery, sourceProfileQuery, sourceStatsQuery };
};

const useAtlasOperationsRefresh = (selectedSourceName: string | null) => {
  const queryClient = useQueryClient();
  const refreshAll = useCallback(async () => {
    await Promise.allSettled([
      queryClient.invalidateQueries({ queryKey: ["debug-source-stats-summary"] }),
      queryClient.invalidateQueries({ queryKey: ["debug-cache-status-summary"] }),
      queryClient.invalidateQueries({ queryKey: ["wiki-index-status"] }),
      queryClient.invalidateQueries({ queryKey: ["wiki-source-profile", selectedSourceName] }),
      queryClient.invalidateQueries({ queryKey: ["atlas"] }),
      queryClient.invalidateQueries({ queryKey: ["wiki-source-profile"] }),
    ]);
  }, [queryClient, selectedSourceName]);
  const handleRefreshAll = useCallback(() => {
    void refreshAll();
  }, [refreshAll]);
  const handleSourceProfileRefresh = useCallback(async () => {
    if (!hasText(selectedSourceName)) {
      return;
    }
    await queryClient.invalidateQueries({
      queryKey: ["wiki-source-profile", selectedSourceName],
    });
  }, [queryClient, selectedSourceName]);
  return { handleRefreshAll, handleSourceProfileRefresh };
};

export const AtlasOperationsSheet = ({
  open,
  onOpenChange,
  activeTab,
  onTabChange,
  selectedSourceName,
}: Readonly<AtlasOperationsSheetProps>): ReactElement => {
  const { cacheStatusQuery, indexStatusQuery, sourceProfileQuery, sourceStatsQuery } =
    useAtlasOperationsQueries(open, selectedSourceName);
  const { handleRefreshAll, handleSourceProfileRefresh } =
    useAtlasOperationsRefresh(selectedSourceName);
  const tabs = useMemo(() => [...WORKSPACE_TABS], []);

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="top-auto bottom-0 left-1/2 flex h-[min(82vh,880px)] w-[min(1320px,calc(100%-1rem))] max-w-none translate-y-0 flex-col gap-0 rounded-b-none border-white/10 bg-[#0d0f0c]/[0.99] p-4 text-[#f0ede4] shadow-2xl">
        <DialogTitle className="-mx-4 -mt-4 border-b border-white/10 px-5 pb-1 pt-5 pr-14 font-serif text-3xl font-normal">
          Atlas operations
        </DialogTitle>
        <DialogDescription className="-mx-4 border-b border-white/10 px-5 pb-5 pr-14 text-[#77736a]">
          Inspect ingestion, parser, model, storage, and error state without shrinking the
          investigation graph.
        </DialogDescription>
        <SourceIntelligenceOperations
          activeTab={activeTab}
          onTabChange={onTabChange}
          tabs={tabs}
          sourceStats={sourceStatsQuery.data ?? EMPTY_SOURCE_STATS}
          cacheStatus={cacheStatusQuery.data ?? null}
          wikiIndexStatus={indexStatusQuery.data}
          selectedSourceName={selectedSourceName}
          selectedSourceProfile={sourceProfileQuery.data ?? null}
          onRefreshAll={handleRefreshAll}
          onSourceProfileRefresh={handleSourceProfileRefresh}
        />
      </DialogContent>
    </Dialog>
  );
};
