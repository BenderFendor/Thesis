"use client";

import type { ReactElement } from "react";
import { useQuery } from "@tanstack/react-query";
import {
  fetchEntityProfile,
  fetchSourceProfile,
} from "@/lib/api/endpoints-profiles";
import type { EntityProfile } from "@/lib/api/endpoints-profiles";
import type { DeepReadonly } from "@/lib/deep-readonly";
import { hasText } from "@/lib/utils";
import { EntityProfileCard } from "./entity-profile";

// Profile headers that load their own data. A missing profile renders nothing; pages say "not
// yet researched" for their empty sections themselves.

const PROFILE_STALE_MS = 10 * 60 * 1000;

const renderProfile = (
  name: string,
  profile: DeepReadonly<EntityProfile> | null | undefined,
  graphHref: string | null,
): ReactElement | null => {
  if (profile === null || profile === undefined) {
    return null;
  }
  return <EntityProfileCard graphHref={graphHref} name={name} profile={profile} />;
};

/**
 * The Atlas graph focused on an entity.
 * @param {string} entityId An Atlas id such as `person:ent_…`, or a bare evidence id.
 * @returns {string | null} The graph link, or null for a bare id with no graph node id.
 */
const graphHrefFor = (entityId: string): string | null => {
  if (!entityId.includes(":")) {
    return null;
  }
  return `/wiki/ownership?selected=${encodeURIComponent(entityId)}`;
};

/**
 * Profile of an evidence entity, by bare or Atlas id.
 * @param {DeepReadonly<{ entityId: string; name: string }>} props Entity id and display name.
 * @returns {ReactElement | null} The profile, or nothing when none has been read.
 */
const EntityProfileHeader = (
  props: DeepReadonly<{ entityId: string; name: string }>,
): ReactElement | null => {
  const { data } = useQuery({
    enabled: hasText(props.entityId),
    queryFn: () => fetchEntityProfile(props.entityId),
    queryKey: ["entity-profile", props.entityId],
    staleTime: PROFILE_STALE_MS,
  });
  return renderProfile(props.name, data, graphHrefFor(props.entityId));
};

/**
 * Profile of the Wikidata item found for a catalog outlet.
 * @param {DeepReadonly<{ sourceName: string }>} props Catalog source name.
 * @returns {ReactElement | null} The profile, or nothing when none has been read.
 */
const SourceProfileHeader = (
  props: DeepReadonly<{ sourceName: string }>,
): ReactElement | null => {
  const { data } = useQuery({
    enabled: hasText(props.sourceName),
    queryFn: () => fetchSourceProfile(props.sourceName),
    queryKey: ["source-profile", props.sourceName],
    staleTime: PROFILE_STALE_MS,
  });
  return renderProfile(props.sourceName, data, null);
};

export { EntityProfileHeader, SourceProfileHeader };
