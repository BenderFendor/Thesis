import Link from "next/link";
import { ChevronLeft, ExternalLink, Loader2, Search, Users } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Input } from "@/components/ui/input";
import type { DeepReadonly } from "@/lib/deep-readonly";
import type { BylineCard } from "@/lib/api";
import { ReporterIndexControl } from "./reporter-index-control";
import { reporterWikiHref } from "@/lib/routes";


interface SearchInputEvent {
  readonly currentTarget: Readonly<{ value: string }>;
}

const BYLINE_LIMIT = 50;
type ReadonlyBylineCard = DeepReadonly<BylineCard>;

const BylineName = (props: Readonly<{ byline: ReadonlyBylineCard }>) => (
  <div className="min-w-0">
    <h2 className="truncate font-serif text-base font-semibold group-hover:text-white">
      {props.byline.name}
    </h2>
    <p className="mt-1 truncate font-mono text-xs uppercase tracking-widest text-muted-foreground">
      {props.byline.outlet}
    </p>
  </div>
);

const ArticleCount = (props: Readonly<{ count: number }>) => {
  let unit = "articles";
  if (props.count === 1) {
    unit = "article";
  }
  return <span className="shrink-0 font-mono text-xs text-muted-foreground">{props.count} {unit}</span>;
};

const BylineCardHeading = (props: Readonly<{ byline: ReadonlyBylineCard }>) => (
  <div className="flex items-start justify-between gap-3">
    <BylineName byline={props.byline} />
    <ArticleCount count={props.byline.articles} />
  </div>
);

const WikidataBadge = (props: Readonly<{ qid: string }>) => (
  <span className="inline-flex items-center gap-1 text-xs text-sky-300">
    Wikidata {props.qid} <ExternalLink className="h-3 w-3" aria-hidden="true" />
  </span>
);

const BylineBadges = (props: Readonly<{ byline: ReadonlyBylineCard }>) => (
  <div className="mt-3 flex flex-wrap items-center gap-2">
    {props.byline.is_collective && <Badge variant="outline">Collective byline</Badge>}
    <Badge variant="secondary">{props.byline.tier?.label ?? "No match decision"}</Badge>
    {props.byline.wikidata_qid !== null && <WikidataBadge qid={props.byline.wikidata_qid} />}
  </div>
);

const BylineCardView = (props: Readonly<{ byline: ReadonlyBylineCard }>) => (
  <Link
    className="group block rounded-xl border border-white/10 bg-muted/50 p-4 transition-colors hover:bg-muted/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary"
    href={reporterWikiHref(props.byline.alias_id)}
  >
    <BylineCardHeading byline={props.byline} />
    <BylineBadges byline={props.byline} />
    {props.byline.resolution !== null && (
      <p className="mt-3 text-xs leading-5 text-muted-foreground">{props.byline.resolution}</p>
    )}
  </Link>
);

const BylineResultItem = (props: Readonly<{ byline: ReadonlyBylineCard }>) => (
  <li>
    <BylineCardView byline={props.byline} />
  </li>
);

const BylineResultList = (props: Readonly<{ bylines: readonly ReadonlyBylineCard[] }>) => (
  <ul className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
    {props.bylines.map((byline) => <BylineResultItem key={byline.alias_id} byline={byline} />)}
  </ul>
);

const DirectoryLoading = () => (
  <output className="flex justify-center py-20">
    <Loader2 className="h-6 w-6 animate-spin text-muted-foreground" aria-hidden="true" />
    <span className="sr-only">Loading bylines…</span>
  </output>
);

const DirectoryError = (props: Readonly<{ error: DeepReadonly<Error> }>) => (
  <p className="border border-status-error/40 bg-status-error/20 p-4 text-sm text-status-error" role="alert">
    Byline directory unavailable: {props.error.message}
  </p>
);

const DirectoryEmpty = () => (
  <div className="py-20 text-center text-muted-foreground">
    <p className="font-serif text-lg">No bylines found</p>
    <p className="mt-1 text-sm">Try a different name or outlet search.</p>
  </div>
);

const DirectoryResults = (
  props: Readonly<{
    bylines: readonly ReadonlyBylineCard[] | undefined;
    error: DeepReadonly<Error> | null;
    isLoading: boolean;
  }>,
) => {
  if (props.isLoading) {
    return <DirectoryLoading />;
  }
  if (props.error !== null) {
    return <DirectoryError error={props.error} />;
  }
  if (props.bylines === undefined || props.bylines.length === 0) {
    return <DirectoryEmpty />;
  }
  return <BylineResultList bylines={props.bylines} />;
};

const DirectoryHeaderTitle = () => (
  <div className="min-w-0 flex-1">
    <h1 className="flex items-center gap-2 font-serif text-xl font-semibold">
      <Users className="h-5 w-5" aria-hidden="true" /> Byline Directory
    </h1>
    <p className="font-mono text-xs uppercase tracking-widest text-muted-foreground">
      Outlet-scoped bylines and resolution evidence
    </p>
  </div>
);

const DirectoryHeaderStats = (props: Readonly<{ count: number; offset: number }>) => (
  <span aria-hidden="true" className="hidden text-right font-mono text-xs text-muted-foreground sm:block">
    {props.count} returned · page {Math.floor(props.offset / BYLINE_LIMIT) + 1}
  </span>
);

const DirectoryHeaderContent = (props: Readonly<{ count: number; offset: number }>) => (
  <div className="container mx-auto flex items-center gap-3 px-4 py-3">
    <Link
      href="/wiki/ownership"
      aria-label="Back to Intelligence Atlas"
      className="text-muted-foreground transition-colors hover:text-foreground"
    >
      <ChevronLeft className="h-5 w-5" aria-hidden="true" />
    </Link>
    <DirectoryHeaderTitle />
    <DirectoryHeaderStats count={props.count} offset={props.offset} />
  </div>
);

const DirectoryHeader = (props: Readonly<{ count: number; offset: number }>) => (
  <header className="sticky top-0 z-40 border-b border-white/10 bg-background/95 backdrop-blur">
    <DirectoryHeaderContent count={props.count} offset={props.offset} />
  </header>
);

const DirectorySearchField = (props: Readonly<{ onChange: (event: SearchInputEvent) => void }>) => (
  <div className="max-w-xl">
    <label className="relative block" htmlFor="reporter-search">
      <span className="sr-only">Search byline or outlet</span>
      <Search
        className="absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground"
        aria-hidden="true"
      />
      <Input
        id="reporter-search"
        onChange={props.onChange}
        placeholder="Search byline or outlet…"
        className="h-10 border-white/10 bg-muted/50 pl-9 text-sm"
      />
    </label>
  </div>
);

const DirectoryPageNavigation = (
  props: Readonly<{
    hasNextPage: boolean;
    isLoading: boolean;
    offset: number;
    onNextPage: () => void;
    onPreviousPage: () => void;
  }>,
) => (
  <nav aria-label="Byline directory pages" className="flex items-center justify-between">
    <button
      className="rounded-md border border-white/15 px-3 py-2 text-sm hover:bg-white/5 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary disabled:opacity-50"
      disabled={props.offset === 0 || props.isLoading}
      onClick={props.onPreviousPage}
      type="button"
    >
      Previous page
    </button>
    <span className="text-xs text-muted-foreground">
      Page {Math.floor(props.offset / BYLINE_LIMIT) + 1}
    </span>
    <button
      className="rounded-md border border-white/15 px-3 py-2 text-sm hover:bg-white/5 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary disabled:opacity-50"
      disabled={!props.hasNextPage || props.isLoading}
      onClick={props.onNextPage}
      type="button"
    >
      Next page
    </button>
  </nav>
);

const DirectoryContent = (
  props: Readonly<{
    bylines: readonly ReadonlyBylineCard[] | undefined;
    error: DeepReadonly<Error> | null;
    hasNextPage: boolean;
    isLoading: boolean;
    offset: number;
    onNextPage: () => void;
    onPreviousPage: () => void;
    onSearchChange: (event: SearchInputEvent) => void;
  }>,
) => (
  <main className="container mx-auto space-y-5 px-4 py-6">
    <ReporterIndexControl />
    <DirectorySearchField onChange={props.onSearchChange} />
    <p className="text-xs text-muted-foreground">
      Results are outlet-scoped byline records; each request returns up to {BYLINE_LIMIT} entries.
    </p>
    <output aria-live="polite" className="sr-only">
      {props.bylines?.length ?? 0} bylines returned · page {Math.floor(props.offset / BYLINE_LIMIT) + 1}
    </output>
    <DirectoryResults bylines={props.bylines} error={props.error} isLoading={props.isLoading} />
    <DirectoryPageNavigation
      hasNextPage={props.hasNextPage}
      isLoading={props.isLoading}
      offset={props.offset}
      onNextPage={props.onNextPage}
      onPreviousPage={props.onPreviousPage}
    />
  </main>
);

const ReporterDirectoryLayout = (
  props: Readonly<{
    bylines: readonly ReadonlyBylineCard[] | undefined;
    error: DeepReadonly<Error> | null;
    hasNextPage: boolean;
    isLoading: boolean;
    offset: number;
    onNextPage: () => void;
    onPreviousPage: () => void;
    onSearchChange: (event: SearchInputEvent) => void;
  }>,
) => (
  <>
    <DirectoryHeader count={props.bylines?.length ?? 0} offset={props.offset} />
    <DirectoryContent
      bylines={props.bylines}
      error={props.error}
      hasNextPage={props.hasNextPage}
      isLoading={props.isLoading}
      offset={props.offset}
      onNextPage={props.onNextPage}
      onPreviousPage={props.onPreviousPage}
      onSearchChange={props.onSearchChange}
    />
  </>
);

export { BYLINE_LIMIT, ReporterDirectoryLayout };
export type { SearchInputEvent };
