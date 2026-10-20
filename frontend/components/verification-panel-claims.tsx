import { useCallback } from "react";
import { ChevronDown, ChevronUp, ExternalLink, RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { ScrollArea } from "@/components/ui/scroll-area";
import type {
  ClaimCardProps,
  ReadonlySourceInfo,
  ReadonlyVerificationResult,
  SourceCardProps,
} from "./verification-panel-types";

const getPluralSuffix = (count: number): string => {
  if (count === 1) {
    return "";
  }
  return "s";
};

const VerificationRefreshButton = ({
  isLoading,
  onRunVerification,
}: Readonly<{ isLoading: boolean; onRunVerification: () => void }>) => (
  <Button variant="ghost" size="sm" onClick={onRunVerification} disabled={isLoading}>
    <RefreshCw className={getRefreshClassName(isLoading)} />
    Refresh
  </Button>
);

const getRefreshClassName = (isLoading: boolean): string => {
  if (isLoading) {
    return "w-3 h-3 mr-1 animate-spin";
  }
  return "w-3 h-3 mr-1";
};

const VerificationSummaryHeader = ({
  isLoading,
  onRunVerification,
}: Readonly<{ isLoading: boolean; onRunVerification: () => void }>) => (
  <div className="flex items-center justify-between">
    <span className="text-sm font-medium">Source Cross-reference</span>
    <VerificationRefreshButton isLoading={isLoading} onRunVerification={onRunVerification} />
  </div>
);

const VerificationSummary = ({
  isLoading,
  onRunVerification,
  result,
}: Readonly<{
  readonly isLoading: boolean;
  readonly onRunVerification: () => void;
  readonly result: ReadonlyVerificationResult;
}>) => {
  const sourceCount = Object.keys(result.sources).length;
  return (
    <div className="space-y-2">
      <VerificationSummaryHeader isLoading={isLoading} onRunVerification={onRunVerification} />
      <p className="text-xs text-muted-foreground">
        {result.total_claims} research claim{getPluralSuffix(result.total_claims)} ·{" "}
        {result.with_related_sources} with related-source reference
        {getPluralSuffix(result.with_related_sources)} · {result.without_related_sources} without
        related-source reference{getPluralSuffix(result.without_related_sources)} · {sourceCount} source
        record{getPluralSuffix(sourceCount)} · {result.duration_ms}ms
      </p>
    </div>
  );
};

const VerificationClaimListItems = ({
  expandedClaims,
  onToggleClaim,
  result,
}: Readonly<{
  readonly expandedClaims: ReadonlySet<string>;
  readonly onToggleClaim: (claimId: string) => void;
  readonly result: ReadonlyVerificationResult;
}>) => (
  <div className="space-y-2">
    {result.verified_claims.map((claim) => (
      <ClaimCard
        key={claim.id}
        claim={claim}
        sources={result.sources}
        isExpanded={expandedClaims.has(claim.id)}
        onToggle={onToggleClaim}
      />
    ))}
  </div>
);

const VerificationClaimList = ({
  expandedClaims,
  onToggleClaim,
  result,
}: Readonly<{
  readonly expandedClaims: ReadonlySet<string>;
  readonly onToggleClaim: (claimId: string) => void;
  readonly result: ReadonlyVerificationResult;
}>) => (
  <ScrollArea className="max-h-[400px]">
    <VerificationClaimListItems
      expandedClaims={expandedClaims}
      onToggleClaim={onToggleClaim}
      result={result}
    />
  </ScrollArea>
);

const VerificationResults = ({
  expandedClaims,
  isLoading,
  onRunVerification,
  onToggleClaim,
  result,
}: Readonly<{
  readonly expandedClaims: ReadonlySet<string>;
  readonly isLoading: boolean;
  readonly onRunVerification: () => void;
  readonly onToggleClaim: (claimId: string) => void;
  readonly result: ReadonlyVerificationResult;
}>) => (
  <>
    <VerificationSummary
      isLoading={isLoading}
      onRunVerification={onRunVerification}
      result={result}
    />
    <VerificationClaimList
      expandedClaims={expandedClaims}
      onToggleClaim={onToggleClaim}
      result={result}
    />
  </>
);

const ClaimExpansionIcon = ({ isExpanded }: Readonly<{ isExpanded: boolean }>) => {
  if (isExpanded) {
    return <ChevronUp aria-hidden="true" className="w-4 h-4 text-muted-foreground" />;
  }
  return <ChevronDown aria-hidden="true" className="w-4 h-4 text-muted-foreground" />;
};

const ClaimHeaderText = ({ claim }: Readonly<Pick<ClaimCardProps, "claim">>) => (
  <span className="block min-w-0 flex-1 text-left text-sm">
    {claim.claim_text}
  </span>
);

const ClaimHeaderReferences = ({
  claim,
  isExpanded,
}: Readonly<Pick<ClaimCardProps, "claim" | "isExpanded">>) => (
  <span className="flex shrink-0 items-center gap-2 text-xs text-muted-foreground">
    <span>
      {claim.related_sources.length} related source{getPluralSuffix(claim.related_sources.length)}
    </span>
    {claim.footnotes.length > 0 && <span>Footnotes {claim.footnotes.join(", ")}</span>}
    <ClaimExpansionIcon isExpanded={isExpanded} />
  </span>
);

const ClaimCardButton = ({
  claim,
  isExpanded,
  onToggle,
}: Readonly<Pick<ClaimCardProps, "claim" | "isExpanded" | "onToggle">>) => {
  const handleToggle = useCallback(() => {
    onToggle(claim.id);
  }, [claim.id, onToggle]);
  return (
    <button
      type="button"
      aria-expanded={isExpanded}
      onClick={handleToggle}
      className="w-full rounded-sm p-3 text-left transition-colors hover:bg-muted/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary"
    >
      <span className="flex items-start gap-2">
        <ClaimHeaderText claim={claim} />
        <ClaimHeaderReferences claim={claim} isExpanded={isExpanded} />
      </span>
      <ClaimRecheckMessage claim={claim} />
    </button>
  );
};

const ClaimRecheckMessage = ({ claim }: Readonly<Pick<ClaimCardProps, "claim">>) => {
  if (!claim.needs_recheck) {
    return null;
  }
  const reason = claim.recheck_reason?.trim();
  let suffix = ".";
  if (reason !== undefined && reason !== "") {
    suffix = `: ${reason}`;
  }
  return (
    <span className="mt-1 block text-xs text-yellow-600 dark:text-yellow-400">
      Related-source recheck needed{suffix}
    </span>
  );
};

const formatSourceAssessment = (score: number): string => `${Math.round(score * 100)}%`;

const SourceCardMetadata = ({ source }: Readonly<Pick<SourceCardProps, "source">>) => (
  <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
    <span>{source.domain}</span>
    <span>{source.source_type.split("_").join(" ")}</span>
    {source.published_at !== null && source.published_at !== undefined && (
      <time dateTime={source.published_at}>Published {source.published_at}</time>
    )}
    <span title="This assessment describes the source, not whether it supports the claim.">
      Source credibility assessment: {formatSourceAssessment(source.credibility_score)}
    </span>
  </div>
);

const SourceCardSummary = ({ source }: Readonly<Pick<SourceCardProps, "source">>) => {
  if (source.excerpt === null || source.excerpt === undefined || source.excerpt.trim() === "") {
    return null;
  }
  return <p className="mt-1 whitespace-pre-wrap text-xs text-muted-foreground">{source.excerpt}</p>;
};

const SourceCardBody = ({ source }: Readonly<Pick<SourceCardProps, "source">>) => (
  <div className="min-w-0 flex-1">
    <p className="break-words text-sm font-medium">{source.title ?? source.domain}</p>
    <SourceCardMetadata source={source} />
    <SourceCardSummary source={source} />
  </div>
);

const SourceCard = ({ source }: Readonly<SourceCardProps>) => (
  <a
    href={source.url}
    target="_blank"
    rel="noopener noreferrer"
    className="flex items-start gap-2 rounded bg-background p-2 transition-colors hover:bg-muted/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary"
  >
    <SourceCardBody source={source} />
    <ExternalLink aria-hidden="true" className="mt-1 h-3 w-3 shrink-0 text-muted-foreground" />
  </a>
);

const ClaimSources = ({ claim, sources }: Readonly<Pick<ClaimCardProps, "claim" | "sources">>) => {
  const claimSources = claim.related_sources
    .map((sourceId) => sources[sourceId])
    .filter((source): source is ReadonlySourceInfo => source !== undefined),
    missingSourceIds = claim.related_sources.filter((sourceId) => sources[sourceId] === undefined);
  if (claim.related_sources.length === 0) {
    return (
      <div className="border-t bg-muted/30 p-3 text-sm text-muted-foreground">
        No related source cross-references were returned for this claim.
      </div>
    );
  }
  return (
    <div className="space-y-2 border-t bg-muted/30 p-3">
      <p className="text-xs font-medium uppercase tracking-wide text-muted-foreground">
        Related Sources ({claim.related_sources.length})
      </p>
      {claimSources.map((source) => (
        <SourceCard key={source.id} source={source} />
      ))}
      {missingSourceIds.length > 0 && (
        <p className="text-xs text-muted-foreground">
          Source metadata was not returned for reference IDs: {missingSourceIds.join(", ")}
        </p>
      )}
    </div>
  );
};

const ClaimCardDetails = (props: Readonly<Pick<ClaimCardProps, "claim" | "sources">>) => (
  <ClaimSources claim={props.claim} sources={props.sources} />
);

const ClaimCard = ({ claim, sources, isExpanded, onToggle }: Readonly<ClaimCardProps>) => (
  <div className="border rounded-md overflow-hidden">
    <ClaimCardButton claim={claim} isExpanded={isExpanded} onToggle={onToggle} />
    {isExpanded && <ClaimCardDetails claim={claim} sources={sources} />}
  </div>
);

export { VerificationResults };
