"use client";
import { hasText } from "@/lib/utils";

import { OrganizationWikiView } from "./organization-wiki-view";
import { useParams } from "next/navigation";

const OrganizationProfilePage = () => {
  const params = useParams();
  const rawId = (() => {
  if (Array.isArray(params.id)) {
    return params.id[0];
  }
  return params.id;
})();
  const evidenceEntityId = (() => {
  if (hasText(rawId)) {
    return decodeURIComponent(rawId);
  }
  return "";
})();
  const entityId = (() => {
  if (hasText(evidenceEntityId)) {
    return `organization:${evidenceEntityId}`;
  }
  return "";
})();
  return <OrganizationWikiView entityId={entityId} evidenceEntityId={evidenceEntityId} />;
};

export default OrganizationProfilePage;
