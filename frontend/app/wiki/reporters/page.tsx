"use client";

import { useCallback, useState } from "react";
import type { ChangeEvent } from "react";
import type { DeepReadonly } from "@/lib/deep-readonly";
import { useQuery } from "@tanstack/react-query";
import { GlobalNavigation } from "@/components/global-navigation";
import { fetchBylines } from "@/lib/api";
import type { BylineCard } from "@/lib/api";
import { BYLINE_LIMIT, ReporterDirectoryLayout } from "./reporter-directory-components";

const getBylineSearchParams = (search: string) => {
  if (search.length === 0) {
    return {};
  }
  return { search };
};

const ReporterDirectoryPage = () => {
  const [search, setSearch] = useState("");
  const [offset, setOffset] = useState(0);
  const normalizedSearch = search.trim();
  const { data, error, isLoading } = useQuery<readonly BylineCard[]>({
    queryFn: () => fetchBylines({
      include_collective: true,
      limit: BYLINE_LIMIT,
      offset,
      ...getBylineSearchParams(normalizedSearch),
    }),
    queryKey: ["bylines", normalizedSearch, BYLINE_LIMIT, offset],
    retry: 1,
  });
  const handleSearchChange = useCallback((event: DeepReadonly<ChangeEvent<HTMLInputElement>>) => {
    setSearch(event.currentTarget.value);
    setOffset(0);
  }, []);
  const handlePreviousPage = useCallback(() => {
    setOffset((current) => Math.max(0, current - BYLINE_LIMIT));
  }, []);
  const handleNextPage = useCallback(() => {
    setOffset((current) => current + BYLINE_LIMIT);
  }, []);
  const hasNextPage = data?.length === BYLINE_LIMIT;

  return (
    <div className="flex min-h-screen bg-background text-foreground">
      <GlobalNavigation />
      <ReporterDirectoryLayout
        bylines={data}
        error={error ?? null}
        hasNextPage={hasNextPage}
        isLoading={isLoading}
        offset={offset}
        onNextPage={handleNextPage}
        onPreviousPage={handlePreviousPage}
        onSearchChange={handleSearchChange}
      />
    </div>
  );
};

export default ReporterDirectoryPage;
