"use client";

import { useQuery } from "@tanstack/react-query";
import { ChevronLeft, ExternalLink, Loader2 } from "lucide-react";
import Link from "next/link";
import { GlobalNavigation } from "@/components/global-navigation";
import { Badge } from "@/components/ui/badge";
import { Panel } from "@/features/wiki/ui/wiki-primitives";
import { fetchBylineProfile } from "@/lib/api";
import type { BylineProfile } from "@/lib/api";
import type { DeepReadonly } from "@/lib/deep-readonly";
import { reporterWikiHref } from "@/lib/routes";

interface ReporterWikiViewProps {
  readonly reporterId: number;
}

type ReadonlyBylineProfile = DeepReadonly<BylineProfile>;
type ReadonlyBylineAlias = ReadonlyBylineProfile["linked_aliases"][number];
type ReadonlyCoAuthor = ReadonlyBylineProfile["co_authors"][number];
type ReadonlyRecentArticle = ReadonlyBylineProfile["recent_articles"][number];
type BylineWikidataCandidates = NonNullable<ReadonlyBylineProfile["wikidata"]>["candidates"];

const isHttpUrl = (value: string): boolean => {
  try {
    const url = new URL(value);
    return url.protocol === "https:" || url.protocol === "http:";
  } catch {
    return false;
  }
};

const ExternalRecordLink = (props: Readonly<{ href: string; label: string }>) => {
  if (!isHttpUrl(props.href)) {
    return null;
  }
  return (
    <a
      className="inline-flex items-center gap-1 text-sm text-sky-300 underline-offset-2 hover:underline"
      href={props.href}
      rel="noreferrer"
      target="_blank"
    >
      {props.label} <ExternalLink className="h-3 w-3" aria-hidden="true" />
    </a>
  );
};

const BylineProfileHeaderIdentity = (props: Readonly<{ data: ReadonlyBylineProfile }>) => (
  <div className="mt-5 border-l-2 border-primary/60 pl-5">
    <p className="font-mono text-xs uppercase tracking-widest text-muted-foreground">
      Outlet-scoped byline record
    </p>
    <h1 className="mt-1 font-serif text-3xl font-semibold">{props.data.name}</h1>
    <BylineProfileBadges data={props.data} />
  </div>
);

const BylineProfileBadges = (props: Readonly<{ data: ReadonlyBylineProfile }>) => (
  <div className="mt-3 flex flex-wrap items-center gap-2">
    <Badge variant="outline">{props.data.outlet}</Badge>
    <Badge variant="secondary">{props.data.tier?.label ?? "No match decision"}</Badge>
    {props.data.is_collective && <Badge variant="outline">Collective byline</Badge>}
    {props.data.wikidata_qid !== null && <Badge variant="outline">Wikidata {props.data.wikidata_qid}</Badge>}
  </div>
);

const BylineProfileHeader = (props: Readonly<{ data: ReadonlyBylineProfile }>) => (
  <header className="mx-auto max-w-6xl px-4 pt-6">
    <Link
      href="/wiki/reporters"
      className="inline-flex items-center gap-2 text-sm text-muted-foreground transition-colors hover:text-foreground"
    >
      <ChevronLeft className="h-4 w-4" aria-hidden="true" /> Back to byline directory
    </Link>
    <BylineProfileHeaderIdentity data={props.data} />
  </header>
);

const ProfileFact = (props: Readonly<{ label: string; value: string }>) => (
  <div className="rounded-xl border border-white/5 bg-black/20 p-4">
    <dt className="font-mono text-xs uppercase tracking-widest text-muted-foreground">{props.label}</dt>
    <dd className="mt-2 text-sm">{props.value}</dd>
  </div>
);

const ProfileFacts = (props: Readonly<{ data: ReadonlyBylineProfile }>) => (
  <dl className="grid gap-3 sm:grid-cols-2">
    <ProfileFact label="Articles" value={String(props.data.articles)} />
    <ProfileFact label="Resolution" value={props.data.resolution ?? "No resolution recorded"} />
    <ProfileFact label="First article" value={props.data.first_article ?? "Not recorded"} />
    <ProfileFact label="Most recent article" value={props.data.last_article ?? "Not recorded"} />
  </dl>
);

const EvidenceItem = (props: Readonly<{ evidence: string }>) => <li>{props.evidence}</li>;

const EvidenceList = (props: Readonly<{ evidence: readonly string[] }>) => {
  if (props.evidence.length === 0) {
    return <p className="text-sm text-muted-foreground">No resolution evidence is recorded.</p>;
  }
  return (
    <ul className="list-disc space-y-2 pl-5 text-sm leading-6 text-foreground/90">
      {props.evidence.map((item) => <EvidenceItem key={item} evidence={item} />)}
    </ul>
  );
};

const EvidenceSection = (props: Readonly<{ evidence: readonly string[] }>) => (
  <Panel title="Resolution Evidence" eyebrow="Observed support for this outlet-scoped byline">
    <EvidenceList evidence={props.evidence} />
  </Panel>
);

const LinkedAliasItem = (props: Readonly<{ alias: ReadonlyBylineAlias }>) => (
  <li className="rounded-xl border border-white/5 bg-black/20 p-3">
    <Link className="font-serif text-sky-200 hover:underline" href={reporterWikiHref(props.alias.alias_id)}>
      {props.alias.name}
    </Link>
    <p className="mt-1 text-xs text-muted-foreground">{props.alias.outlet} · {props.alias.reason}</p>
  </li>
);

const LinkedAliasContent = (props: Readonly<{ aliases: readonly ReadonlyBylineAlias[] }>) => {
  if (props.aliases.length === 0) {
    return <p className="mt-2 text-sm text-muted-foreground">No linked aliases recorded.</p>;
  }
  return (
    <ul className="mt-2 space-y-2">
      {props.aliases.map((alias) => <LinkedAliasItem key={alias.alias_id} alias={alias} />)}
    </ul>
  );
};

const LinkedAliasGroup = (props: Readonly<{ aliases: readonly ReadonlyBylineAlias[] }>) => (
  <section aria-labelledby="linked-aliases-heading">
    <h2 id="linked-aliases-heading" className="font-mono text-xs uppercase tracking-widest text-muted-foreground">
      Linked aliases
    </h2>
    <LinkedAliasContent aliases={props.aliases} />
  </section>
);

const CoAuthorArticleCount = (props: Readonly<{ count: number }>) => {
  let label = "articles";
  if (props.count === 1) {
    label = "article";
  }
  return <>{props.count} shared {label}</>;
};

const CoAuthorItem = (props: Readonly<{ coauthor: ReadonlyCoAuthor }>) => (
  <li className="rounded-xl border border-white/5 bg-black/20 p-3">
    <Link className="font-serif text-sky-200 hover:underline" href={reporterWikiHref(props.coauthor.alias_id)}>
      {props.coauthor.name}
    </Link>
    <p className="mt-1 text-xs text-muted-foreground">
      {props.coauthor.outlet} · <CoAuthorArticleCount count={props.coauthor.shared_articles} />
    </p>
  </li>
);

const CoAuthorContent = (props: Readonly<{ coauthors: readonly ReadonlyCoAuthor[] }>) => {
  if (props.coauthors.length === 0) {
    return <p className="mt-2 text-sm text-muted-foreground">No co-author links recorded.</p>;
  }
  return (
    <ul className="mt-2 space-y-2">
      {props.coauthors.map((coauthor) => <CoAuthorItem key={coauthor.alias_id} coauthor={coauthor} />)}
    </ul>
  );
};

const CoAuthorGroup = (props: Readonly<{ coauthors: readonly ReadonlyCoAuthor[] }>) => (
  <section aria-labelledby="coauthors-heading">
    <h2 id="coauthors-heading" className="font-mono text-xs uppercase tracking-widest text-muted-foreground">
      Co-authors in the corpus
    </h2>
    <CoAuthorContent coauthors={props.coauthors} />
  </section>
);

const AliasColumns = (props: Readonly<{ data: ReadonlyBylineProfile }>) => (
  <div className="grid gap-4 lg:grid-cols-2">
    <LinkedAliasGroup aliases={props.data.linked_aliases} />
    <CoAuthorGroup coauthors={props.data.co_authors} />
  </div>
);

const AliasLinks = (props: Readonly<{ data: ReadonlyBylineProfile }>) => (
  <Panel title="Related Bylines" eyebrow="Explicit alias and co-author links from the record">
    <AliasColumns data={props.data} />
  </Panel>
);

const ExternalPageItem = (props: Readonly<{ url: string }>) => (
  <li>
    <ExternalRecordLink href={props.url} label={props.url} />
  </li>
);

const ExternalPageList = (props: Readonly<{
  authorPages: readonly string[];
  sameAs: readonly string[];
}>) => {
  if (props.authorPages.length + props.sameAs.length === 0) {
    return <p className="text-sm text-muted-foreground">No external pages are recorded.</p>;
  }
  return (
    <ul className="space-y-2">
      {props.authorPages.map((url) => <ExternalPageItem key={`author-${url}`} url={url} />)}
      {props.sameAs.map((url) => <ExternalPageItem key={`same-as-${url}`} url={url} />)}
    </ul>
  );
};

const ExternalPages = (props: Readonly<{ data: ReadonlyBylineProfile }>) => (
  <Panel title="External Pages" eyebrow="URLs recorded for this byline">
    <ExternalPageList authorPages={props.data.author_pages} sameAs={props.data.same_as} />
  </Panel>
);

const getWikidataUrl = (qid: string | null): string | null => {
  if (qid === null) {
    return null;
  }
  return `https://www.wikidata.org/wiki/${encodeURIComponent(qid)}`;
};

const getCandidateCount = (candidates: BylineWikidataCandidates): number | null => {
  if (Array.isArray(candidates)) {
    return candidates.length;
  }
  return null;
};

const WikidataState = (props: Readonly<{ state: string }>) => (
  <p>State: <span className="font-mono">{props.state}</span></p>
);

const CandidateSummary = (props: Readonly<{ count: number | null }>) => {
  if (props.count === null) {
    return <p className="text-muted-foreground">Candidate data is not available as a list.</p>;
  }
  return <p className="text-muted-foreground">{props.count} candidates returned.</p>;
};

const WikidataDetails = (props: Readonly<{ data: NonNullable<ReadonlyBylineProfile["wikidata"]> }>) => {
  const url = getWikidataUrl(props.data.qid);
  const candidateCount = getCandidateCount(props.data.candidates);
  return (
    <div className="space-y-2 rounded-xl border border-white/5 bg-black/20 p-4 text-sm">
      <WikidataState state={props.data.state} />
      {props.data.qid !== null && <p>QID: {props.data.qid}</p>}
      {props.data.score !== null && <p>Score: {props.data.score}</p>}
      {props.data.explanation !== null && <p className="text-muted-foreground">{props.data.explanation}</p>}
      <CandidateSummary count={candidateCount} />
      {url !== null && <ExternalRecordLink href={url} label="Open Wikidata record" />}
    </div>
  );
};

const WikidataEvidence = (props: Readonly<{ data: ReadonlyBylineProfile }>) => {
  if (props.data.wikidata === null) {
    return (
      <Panel title="Wikidata Resolution" eyebrow="Optional external identity match">
        <p className="text-sm text-muted-foreground">No Wikidata resolution record is available.</p>
      </Panel>
    );
  }
  return (
    <Panel title="Wikidata Resolution" eyebrow="Candidate state returned by the byline service">
      <WikidataDetails data={props.data.wikidata} />
    </Panel>
  );
};

const ArticlePublication = (props: Readonly<{ publishedAt: string | null }>) => {
  if (props.publishedAt === null) {
    return null;
  }
  return <> · {props.publishedAt}</>;
};

const RecentArticleItem = (props: Readonly<{ article: ReadonlyRecentArticle }>) => (
  <li className="rounded-xl border border-white/5 bg-black/20 p-4">
    <a className="font-serif text-sky-200 underline-offset-2 hover:underline" href={props.article.url} rel="noreferrer" target="_blank">
      {props.article.title || props.article.url}
    </a>
    <p className="mt-1 text-xs text-muted-foreground">
      {props.article.source}
      <ArticlePublication publishedAt={props.article.published_at} />
    </p>
  </li>
);

const RecentArticleList = (props: Readonly<{ articles: readonly ReadonlyRecentArticle[] }>) => {
  if (props.articles.length === 0) {
    return <p className="text-sm text-muted-foreground">No recent article records are available.</p>;
  }
  return (
    <ol className="space-y-2">
      {props.articles.map((article) => (
        <RecentArticleItem key={`${article.source}-${article.id}`} article={article} />
      ))}
    </ol>
  );
};

const RecentArticles = (props: Readonly<{ articles: readonly ReadonlyRecentArticle[] }>) => (
  <Panel title="Recent Articles" eyebrow="Articles attributed to this outlet-scoped byline">
    <RecentArticleList articles={props.articles} />
  </Panel>
);

const ReporterProfileMain = (props: Readonly<{ data: ReadonlyBylineProfile }>) => (
  <main className="mx-auto grid max-w-6xl gap-5 px-4 py-6">
    <ProfileFacts data={props.data} />
    <EvidenceSection evidence={props.data.evidence} />
    <AliasLinks data={props.data} />
    <ExternalPages data={props.data} />
    <WikidataEvidence data={props.data} />
    <RecentArticles articles={props.data.recent_articles} />
  </main>
);

const ReporterProfileBackground = () => (
  <div className="pointer-events-none fixed inset-0 z-[-1] bg-[radial-gradient(ellipse_at_top_right,_var(--tw-gradient-stops))] from-primary/10 via-background to-background" />
);

const ReporterProfileContent = (props: Readonly<{ data: ReadonlyBylineProfile }>) => (
  <div className="flex-1 overflow-y-auto">
    <ReporterProfileBackground />
    <BylineProfileHeader data={props.data} />
    <ReporterProfileMain data={props.data} />
  </div>
);

const ReporterLoading = () => (
  <output className="flex flex-1 items-center justify-center" aria-label="Loading byline profile">
    <Loader2 className="h-6 w-6 animate-spin text-muted-foreground" aria-hidden="true" />
  </output>
);

const ReporterErrorContent = (props: Readonly<{ message: string }>) => (
  <div className="mx-auto max-w-xl rounded-xl border border-status-error/40 bg-status-error/20 p-5 text-sm text-status-error" role="alert">
    <Link href="/wiki/reporters" className="text-muted-foreground underline-offset-2 hover:underline">
      Back to byline directory
    </Link>
    <p className="mt-3">Byline profile unavailable: {props.message}</p>
  </div>
);

const ReporterError = (props: Readonly<{ message: string }>) => (
  <main className="flex-1 p-6">
    <ReporterErrorContent message={props.message} />
  </main>
);

const ReporterQueryState = (props: Readonly<{
  data: ReadonlyBylineProfile | undefined;
  error: Error | null;
  isLoading: boolean;
}>) => {
  if (props.isLoading) {
    return <ReporterLoading />;
  }
  if (props.error !== null) {
    return <ReporterError message={props.error.message} />;
  }
  if (props.data === undefined) {
    return <ReporterError message="No profile record was returned." />;
  }
  return <ReporterProfileContent data={props.data} />;
};

const ReporterWikiView = (props: Readonly<ReporterWikiViewProps>) => {
  const query = useQuery({
    enabled: Number.isSafeInteger(props.reporterId) && props.reporterId > 0,
    queryFn: () => fetchBylineProfile(props.reporterId),
    queryKey: ["byline-profile", props.reporterId],
    retry: 1,
  });
  return (
    <div className="flex min-h-screen overflow-hidden bg-background text-foreground">
      <GlobalNavigation />
      <ReporterQueryState
        data={query.data}
        error={query.error}
        isLoading={query.isLoading}
      />
    </div>
  );
};

export { ReporterWikiView };
