"use client";

import { useSearchParams } from "next/navigation";
import { Suspense } from "react";
import { hasText } from "@/lib/utils";
import { PersonWikiView } from "./person-wiki-view";

/**
 * `/wiki/person?id=<evidence entity id>` (link with `personWikiHref`).
 * @returns {ReactElement} The person's wiki view; an empty one when no id is given.
 */
const PersonProfile = () => {
  const evidenceEntityId = useSearchParams().get("id");
  if (!hasText(evidenceEntityId)) {
    return <PersonWikiView entityId="" />;
  }
  return <PersonWikiView entityId={`person:${evidenceEntityId}`} />;
};

const PersonProfilePage = () => (
  <Suspense fallback={null}>
    <PersonProfile />
  </Suspense>
);

export default PersonProfilePage;
