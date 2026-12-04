import { useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import { fetchAtlasIndex } from "@/features/intelligence-atlas/lib/atlas-api";
import { fetchSources, fetchTrending } from "@/lib/api";
import { leadStory } from "./lead-story-model";
import type { LeadStory } from "./lead-story-model";

// Data for the lead story card. The trending query shares its key with the "Latest & Trending"
// feed, so both read one cached response; the owner comes from the outlet's Atlas record.

const TRENDING_REFRESH_MS = 5 * 60 * 1000;
const STALE_MS = 10 * 60 * 1000;
const OWNER_LOOKUP_LIMIT = 5;

const useLeadStory = (): LeadStory | null => {
  const trending = useQuery({
    queryFn: () => fetchTrending("1d", 10),
    queryKey: ["trending-feed", "1d", 10],
    refetchInterval: TRENDING_REFRESH_MS,
    retry: 1,
  });
  const sources = useQuery({ queryFn: fetchSources, queryKey: ["all-sources"], retry: 1, staleTime: 60_000 });
  return useMemo(
    () => leadStory(trending.data?.clusters ?? [], sources.data ?? []),
    [trending.data, sources.data],
  );
};

const useOutletOwner = (outlet: string | null): string | null => {
  const { data } = useQuery({
    enabled: outlet !== null,
    queryFn: ({ signal }) =>
      fetchAtlasIndex({ entityTypes: ["outlet"], limit: OWNER_LOOKUP_LIMIT, "q": outlet ?? "" }, signal),
    queryKey: ["lead-outlet-owner", outlet],
    staleTime: STALE_MS,
  });
  return data?.items.find((node) => node.label === outlet)?.current_parent ?? null;
};

export { useLeadStory, useOutletOwner };
