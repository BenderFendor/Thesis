"use client";

import { use, useEffect } from "react";
import type { ReactElement } from "react";
import { useQuery } from "@tanstack/react-query";
import Link from "next/link";
import { useRouter } from "next/navigation";
import { AppShell } from "@/components/app-shell";
import { getSourceById } from "@/lib/api";

interface RedirectRouter {
  readonly replace: (href: string) => void;
}

interface SourceRedirectProps {
  readonly params: Promise<{ sourceId: string }>;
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
 * Legacy id route: resolves a catalog source id and replaces the URL with its profile page.
 * @param {SourceRedirectProps} props Route params with the catalog source id.
 * @returns {ReactElement} A short status while resolving, or a not-found message.
 */
const SourceRedirectPage = (props: SourceRedirectProps): ReactElement => {
  const { sourceId } = use(props.params);
  const router: RedirectRouter = useRouter();
  const { replace } = router;
  const { data, isFetched } = useQuery({
    queryFn: async () => (await getSourceById(decodeURIComponent(sourceId))) ?? null,
    queryKey: ["source", sourceId],
  });
  useEffect(() => {
    if (data !== undefined && data !== null) {
      replace(`/wiki/source/${encodeURIComponent(data.name)}`);
    }
  }, [data, replace]);
  return (
    <AppShell>
      <SourceRedirectStatus missing={isFetched && data === null} />
    </AppShell>
  );
};

export default SourceRedirectPage;
