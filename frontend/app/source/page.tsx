"use client";

import { Suspense, useEffect } from "react";
import type { ReactElement } from "react";
import { useQuery } from "@tanstack/react-query";
import Link from "next/link";
import { useRouter, useSearchParams } from "next/navigation";
import { AppShell } from "@/components/app-shell";
import { getSourceById } from "@/lib/api";
import { sourceWikiHref } from "@/lib/routes";

interface RedirectRouter {
  readonly replace: (href: string) => void;
}

const SourceRedirectStatus = ({ missing }: Readonly<{ missing: boolean }>): ReactElement => {
  if (!missing) {
    return <p className="p-8 font-mono text-xs uppercase tracking-widest text-muted-foreground">Opening source</p>;
  }
  return (
    <div className="space-y-3 p-8">
      <p className="font-serif text-xl">Source not found</p>
      <p className="text-sm text-muted-foreground">No catalog source has this id.</p>
      <Link href="/" className="text-sm text-primary underline-offset-4 hover:underline">
        Return to the news feed
      </Link>
    </div>
  );
};

/**
 * `/source?id=<catalog source id>` (link with `sourceByIdHref`): resolves the id and replaces
 * the URL with the source's wiki page.
 * @returns {ReactElement} A short status while resolving, or a not-found message.
 */
const SourceRedirect = (): ReactElement => {
  const sourceId = useSearchParams().get("id") ?? "";
  const router: RedirectRouter = useRouter();
  const { replace } = router;
  const { data, isFetched } = useQuery({
    queryFn: async () => (await getSourceById(sourceId)) ?? null,
    queryKey: ["source", sourceId],
  });
  useEffect(() => {
    if (data !== undefined && data !== null) {
      replace(sourceWikiHref(data.name));
    }
  }, [data, replace]);
  return (
    <AppShell>
      <SourceRedirectStatus missing={isFetched && data === null} />
    </AppShell>
  );
};

const SourceRedirectPage = (): ReactElement => (
  <Suspense fallback={null}>
    <SourceRedirect />
  </Suspense>
);

export default SourceRedirectPage;
