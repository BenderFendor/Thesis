"use client";

import { ChevronLeft, Loader2 } from "lucide-react";
import type { ReactElement } from "react";
import { useQuery } from "@tanstack/react-query";
import Link from "next/link";
import { GlobalNavigation } from "@/components/global-navigation";
import { fetchFundingBiasAnalysis } from "@/features/intelligence-atlas/lib/atlas-api";
import type { DeepReadonly } from "@/lib/deep-readonly";
import type { FundingBiasAnalysisViewData } from "./funding-bias-analysis-display";
import { AvailableAnalysis, UnavailableAnalysis } from "./funding-bias-analysis-display";

interface AnalysisContentProps {
  readonly data: FundingBiasAnalysisViewData | undefined;
  readonly error: Readonly<Error> | null;
  readonly isLoading: boolean;
}


const AnalysisBackground = () => (
  <div className="pointer-events-none fixed inset-0 z-[-1] bg-[radial-gradient(ellipse_at_top_right,_var(--tw-gradient-stops))] from-primary/10 via-background to-background" />
);

const AnalysisError = (props: Readonly<{ error: Readonly<Error> | null }>): ReactElement => {
  let message = "Analysis unavailable";
  if (props.error instanceof Error) {
    message = props.error.message;
  }
  return (
    <div role="alert" className="rounded-2xl border border-white/5 bg-black/20 p-8 text-center font-mono text-sm text-status-error">
      {message}
    </div>
  );
};

const AnalysisHeaderCopy = () => (
  <div>
    <div className="text-xs font-mono uppercase tracking-widest text-muted-foreground">
      Analysis
    </div>
    <h1 className="mt-1 font-serif text-3xl">Funding vs. Bias</h1>
    <p className="mt-2 text-sm text-muted-foreground">
      A pre-registered association from the stored funding-analysis trace. The measured axes,
      sample adequacy, category merges, and evidence tiers are shown with the results.
    </p>
  </div>
);

const AnalysisHeader = () => (
  <>
    <Link
      href="/wiki/ownership"
      className="inline-flex items-center gap-2 text-xs font-mono uppercase tracking-widest text-muted-foreground transition-colors hover:text-foreground"
    >
      <ChevronLeft className="h-3 w-3" />
      Intelligence Atlas
    </Link>
    <AnalysisHeaderCopy />
  </>
);

const AnalysisLoading = () => (
  <output className="flex items-center justify-center py-24">
    <Loader2 aria-hidden="true" className="h-6 w-6 animate-spin text-muted-foreground" />
    <span className="sr-only">Loading funding and bias analysis…</span>
  </output>
);

const AnalysisState = (props: DeepReadonly<AnalysisContentProps>) => {
  if (props.isLoading) {
    return <AnalysisLoading />;
  }
  if (props.error !== null || props.data === undefined) {
    return <AnalysisError error={props.error} />;
  }
  if (!props.data.available) {
    return <UnavailableAnalysis />;
  }
  return <AvailableAnalysis data={props.data} />;
};

const AnalysisContentBody = (props: DeepReadonly<AnalysisContentProps>) => (
  <div className="relative z-10 flex-1 overflow-y-auto custom-scrollbar">
    <AnalysisBackground />
    <main className="mx-auto max-w-[1100px] space-y-5 p-4">
      <AnalysisHeader />
      <AnalysisState data={props.data} error={props.error} isLoading={props.isLoading} />
    </main>
  </div>
);

const AnalysisContent = (props: DeepReadonly<AnalysisContentProps>) => (
  <div className="flex min-h-screen overflow-hidden bg-background text-foreground">
    <GlobalNavigation />
    <AnalysisContentBody data={props.data} error={props.error} isLoading={props.isLoading} />
  </div>
);

const FundingBiasAnalysisView = (): ReactElement => {
  const { data, error, isLoading } = useQuery<FundingBiasAnalysisViewData>({
    queryFn: () => fetchFundingBiasAnalysis(),
    queryKey: ["atlas-funding-bias-analysis"],
    retry: 1,
  });
  return <AnalysisContent data={data} error={error} isLoading={isLoading} />;
};

/**
 * Read-only presentation of the stored funding-analysis trace: locked methodology,
 * primary and secondary statistics, sample adequacy, category merges, input evidence
 * tiers, limitations, and the correlation-not-causation caption.
 *
 * @returns {ReactNode} The funding-analysis view.
 */
export { FundingBiasAnalysisView };
