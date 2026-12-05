"use client";

import { useSearchParams } from "next/navigation";
import { Suspense } from "react";
import { hasText } from "@/lib/utils";
import { OrganizationWikiView } from "./organization-wiki-view";

/**
 * `/wiki/organization?id=<evidence entity id>` (link with `organizationWikiHref`).
 * @returns {ReactElement} The organization's wiki view; an empty one when no id is given.
 */
const OrganizationProfile = () => {
  const evidenceEntityId = useSearchParams().get("id");
  if (!hasText(evidenceEntityId)) {
    return <OrganizationWikiView entityId="" evidenceEntityId="" />;
  }
  return (
    <OrganizationWikiView
      entityId={`organization:${evidenceEntityId}`}
      evidenceEntityId={evidenceEntityId}
    />
  );
};

const OrganizationProfilePage = () => (
  <Suspense fallback={null}>
    <OrganizationProfile />
  </Suspense>
);

export default OrganizationProfilePage;
