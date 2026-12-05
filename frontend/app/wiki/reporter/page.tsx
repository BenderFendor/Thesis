"use client";

import { useSearchParams } from "next/navigation";
import { Suspense } from "react";
import { ReporterWikiView } from "./reporter-wiki-view";

/**
 * `/wiki/reporter?id=<reporter id>` (link with `reporterWikiHref`).
 * @returns {ReactElement} The reporter's wiki view.
 */
const ReporterProfile = () => {
  const reporterId = Number(useSearchParams().get("id"));
  return <ReporterWikiView reporterId={reporterId} />;
};

const ReporterProfilePage = () => (
  <Suspense fallback={null}>
    <ReporterProfile />
  </Suspense>
);

export default ReporterProfilePage;
