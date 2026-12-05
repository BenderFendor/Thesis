"use client";

import { useSearchParams } from "next/navigation";
import { Suspense } from "react";
import { SourceWikiView } from "./source-wiki-view";

/**
 * `/wiki/source?name=<catalog source name>` (link with `sourceWikiHref`).
 * @returns {ReactElement} The source's wiki view.
 */
const SourceWiki = () => <SourceWikiView sourceName={useSearchParams().get("name") ?? ""} />;

const SourceWikiPage = () => (
  <Suspense fallback={null}>
    <SourceWiki />
  </Suspense>
);

export default SourceWikiPage;
