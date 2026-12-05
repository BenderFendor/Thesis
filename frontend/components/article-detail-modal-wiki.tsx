"use client";

import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import { Button } from "@/components/ui/button";
import { useCallback, useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import { ReporterProfilePanel } from "@/components/reporter-profile";
import { SourceResearchPanel } from "@/components/source-research-panel";
import { fetchArticleDisclosureSignals } from "@/lib/api";
import type { DisclosureResponse } from "@/lib/api";
import { DisclosureSignalsPanel } from "@/features/intelligence-atlas/evidence-panels";
import type { DisclosureSignalEntry } from "@/features/intelligence-atlas/evidence-panels";
import type { DeepReadonly } from "@/lib/deep-readonly";
import { SourceWikiLink } from "@/components/entity-links";

interface ModalWikiSheetProps {
  readonly open: boolean;
  readonly onOpenChange: (open: boolean) => void;
  readonly tab: "source" | "reporter";
  readonly onTabChange: (tab: "source" | "reporter") => void;
  readonly source: string;
  readonly reporterName: string;
  readonly hasSourceWiki: boolean;
  readonly hasReporterWiki: boolean;
  readonly articleHost?: string;
  readonly articleUrl: string;
  readonly disclosureText: string;
  readonly articleWikiContext: string;
}

interface ModalWikiOverlayProps {
  readonly wikiPanelOpen: boolean;
  readonly setWikiPanelOpen: (open: boolean) => void;
  readonly wikiPanelTab: "source" | "reporter";
  readonly setWikiPanelTab: (tab: "source" | "reporter") => void;
  readonly currentArticle: Readonly<{ readonly source: string; readonly url: string }>;
  readonly reporterName: string;
  readonly hasSourceWiki: boolean;
  readonly hasReporterWiki: boolean;
  readonly articleHost?: string;
  readonly disclosureText: string;
  readonly articleWikiContext: string;
}
const ArticleDisclosureSignals = (props: Readonly<{
  open: boolean;
  source: string;
  articleUrl: string;
  text: string;
}>) => {
  const textAvailable = props.text.trim().length > 0;
  const sourceAvailable = props.source.trim().length > 0;
  const disclosure = useQuery({
    enabled: props.open && textAvailable && sourceAvailable,
    queryFn: () => fetchArticleDisclosureSignals({ source: props.source, text: props.text }),
    queryKey: ["article-disclosure", props.articleUrl, props.source, props.text],
    retry: 1,
  });
  if (!props.open) {
    return null;
  }
  if (!textAvailable) {
    return (
      <p className="mt-4 rounded-lg border border-white/10 bg-muted/20 p-4 text-sm text-muted-foreground">
        Full article text is not available, so disclosure checks were not run. A summary or excerpt is not used.
      </p>
    );
  }
  if (!sourceAvailable) {
    return <p className="mt-4 text-sm text-muted-foreground">Source identity is unavailable for disclosure checks.</p>;
  }
  return (
    <AvailableDisclosureSignals
      data={disclosure.data}
      error={disclosure.error}
      isLoading={disclosure.isLoading}
    />
  );
};

const AvailableDisclosureSignals = ({ data, error, isLoading }: DeepReadonly<{
  data: DisclosureResponse | undefined;
  error: Error | null;
  isLoading: boolean;
}>) => {
  const signals: DisclosureSignalEntry[] = useMemo(
    () => data?.signals.map((signal) => ({ signal })) ?? [],
    [data?.signals],
  );
  if (isLoading) {
    return <output className="mt-4 text-sm text-muted-foreground">Checking disclosure signals in the available article text…</output>;
  }
  if (error instanceof Error) {
    return <p className="mt-4 text-sm text-status-warn" role="alert">Disclosure check unavailable: {error.message}</p>;
  }
  if (data === undefined) {
    return null;
  }
  return (
    <div className="mt-4">
      <DisclosureSignalsPanel
        outletEntityId={data.outlet_entity_id}
        ownersChecked={data.owners_checked}
        source={data.source}
        signals={signals}
        unavailable={data.unavailable}
      />
    </div>
  );
};



const ModalWikiBody = ({
  open,
  tab,
  source,
  reporterName,
  articleHost,
  articleUrl,
  disclosureText,
  articleWikiContext,
}: Readonly<
  Pick<
    ModalWikiSheetProps,
    | "open"
    | "tab"
    | "source"
    | "reporterName"
    | "articleHost"
    | "articleUrl"
    | "disclosureText"
    | "articleWikiContext"
  >
>) => {
  if (tab === "source") {
    return (
      <>
        <SourceResearchPanel sourceName={source} website={articleHost} autoRun />
        <ArticleDisclosureSignals
          articleUrl={articleUrl}
          open={open}
          source={source}
          text={disclosureText}
        />
      </>
    );
  }
  if (reporterName !== "") {
    return (
      <ReporterProfilePanel
        reporterName={reporterName}
        organization={source}
        articleContext={articleWikiContext}
      />
    );
  }
  return (
    <div className="rounded-lg border border-white/10 bg-muted/20 px-4 py-5 text-sm text-muted-foreground">
      Reporter information is not available for this article.
    </div>
  );
},
  ModalWikiContent = ({
    open,
    tab,
    source,
    reporterName,
    articleHost,
    articleUrl,
    disclosureText,
    articleWikiContext,
  }: Readonly<
    Pick<
      ModalWikiSheetProps,
      | "open"
      | "tab"
      | "source"
      | "reporterName"
      | "articleHost"
      | "articleUrl"
      | "disclosureText"
      | "articleWikiContext"
    >
  >) => (
    <div className="flex-1 overflow-y-auto p-4">
      <ModalWikiBody
        open={open}
        tab={tab}
        source={source}
        reporterName={reporterName}
        articleHost={articleHost}
        articleUrl={articleUrl}
        disclosureText={disclosureText}
        articleWikiContext={articleWikiContext}
      />
    </div>
  ),
  ModalWikiHeader = ({
    tab,
    onTabChange,
    source,
    reporterName,
    hasSourceWiki,
    hasReporterWiki,
  }: Readonly<
    Pick<
      ModalWikiSheetProps,
      "tab" | "onTabChange" | "source" | "reporterName" | "hasSourceWiki" | "hasReporterWiki"
    >
  >) => (
    <SheetHeader className="border-b border-white/10 px-5 py-4">
      <ModalWikiTitle tab={tab} source={source} reporterName={reporterName} />
      <ModalWikiOpenLink tab={tab} source={source} />
      <ModalWikiTabs
        tab={tab}
        hasSourceWiki={hasSourceWiki}
        hasReporterWiki={hasReporterWiki}
        onTabChange={onTabChange}
      />
    </SheetHeader>
  ),
  ModalWikiOpenLink = ({ tab, source }: Readonly<Pick<ModalWikiSheetProps, "tab" | "source">>) => {
    if (tab !== "source") {
      return false;
    }
    return (
      <Button variant="outline" size="sm" asChild>
        <SourceWikiLink sourceName={source}>Open full wiki</SourceWikiLink>
      </Button>
    );
  },
  ModalWikiOverlay = (props: ModalWikiOverlayProps) => {
    const handleOpenChange = props.setWikiPanelOpen,
      handleTabChange = props.setWikiPanelTab;
    return (
      <ModalWikiSheet
        open={props.wikiPanelOpen}
        onOpenChange={handleOpenChange}
        tab={props.wikiPanelTab}
        onTabChange={handleTabChange}
        source={props.currentArticle.source}
        reporterName={props.reporterName}
        hasSourceWiki={props.hasSourceWiki}
        hasReporterWiki={props.hasReporterWiki}
        articleHost={props.articleHost}
        articleUrl={props.currentArticle.url}
        disclosureText={props.disclosureText}
        articleWikiContext={props.articleWikiContext}
      />
    );
  },
  ModalWikiSheet = ({
    open,
    onOpenChange,
    tab,
    onTabChange,
    source,
    reporterName,
    hasSourceWiki,
    hasReporterWiki,
    articleHost,
    articleUrl,
    disclosureText,
    articleWikiContext,
  }: Readonly<ModalWikiSheetProps>) => (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent className="flex h-full w-full flex-col border-l border-white/10 bg-background p-0 sm:max-w-xl">
        <ModalWikiHeader
          tab={tab}
          onTabChange={onTabChange}
          source={source}
          reporterName={reporterName}
          hasSourceWiki={hasSourceWiki}
          hasReporterWiki={hasReporterWiki}
        />
        <ModalWikiContent
          open={open}
          tab={tab}
          source={source}
          reporterName={reporterName}
          articleHost={articleHost}
          articleUrl={articleUrl}
          disclosureText={disclosureText}
          articleWikiContext={articleWikiContext}
        />
      </SheetContent>
    </Sheet>
  ),
  ModalWikiTabs = ({
    tab,
    hasSourceWiki,
    hasReporterWiki,
    onTabChange,
  }: Readonly<
    Pick<ModalWikiSheetProps, "tab" | "hasSourceWiki" | "hasReporterWiki" | "onTabChange">
  >) => {
    const handleReporterTabClick = useCallback(() => {
      onTabChange("reporter");
    }, [onTabChange]),
      handleSourceTabClick = useCallback(() => {
        onTabChange("source");
      }, [onTabChange]);

    if (!(hasSourceWiki && hasReporterWiki)) {
      return false;
    }
    return (
      <div className="mt-4 flex items-center gap-2">
        <button
          type="button"
          onClick={handleSourceTabClick}
          className={getWikiTabClassName(tab === "source")}
        >
          Source
        </button>
        <button
          type="button"
          onClick={handleReporterTabClick}
          className={getWikiTabClassName(tab === "reporter")}
        >
          Reporter
        </button>
      </div>
    );
  },
  ModalWikiTitle = ({
    tab,
    source,
    reporterName,
  }: Readonly<Pick<ModalWikiSheetProps, "tab" | "source" | "reporterName">>) => (
    <div>
      <SheetTitle className="font-serif text-xl">
        {getWikiSheetTitle(tab, source, reporterName)}
      </SheetTitle>
      <SheetDescription className="mt-1 text-xs">
        Inline wiki preview from cached public-source research with direct links to the full wiki
        pages.
      </SheetDescription>
    </div>
  ),
  getWikiSheetTitle = (
    tab: ModalWikiSheetProps["tab"],
    source: string,
    reporterName: string,
  ): string => {
    if (tab === "source") {
      return source;
    }
    return reporterName;
  },
  getWikiTabClassName = (active: boolean): string => {
    if (active) {
      return "rounded-md border px-3 py-1.5 text-xs font-mono uppercase tracking-widest transition-colors border-white/20 bg-white/10 text-foreground";
    }
    return "rounded-md border px-3 py-1.5 text-xs font-mono uppercase tracking-widest transition-colors border-white/10 bg-transparent text-muted-foreground hover:bg-white/5";
  };

export { ModalWikiOverlay };
