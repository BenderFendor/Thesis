import { ChevronDown, ChevronUp, Link2, Loader2 } from "lucide-react";
import { CollapsibleTrigger } from "@/components/ui/collapsible";
import { Button } from "@/components/ui/button";
import type { ReadonlyVerificationResult } from "./verification-panel-types";

interface VerificationPanelTriggerProps {
  readonly isLoading: boolean;
  readonly isOpen: boolean;
  readonly result: ReadonlyVerificationResult | null;
}

const VerificationResultBadge = ({ result }: Readonly<{ result: ReadonlyVerificationResult }>) => (
  <span
    aria-label={`${result.total_claims} research claims; ${result.with_related_sources} with related sources; ${result.without_related_sources} without related sources`}
    className="rounded-full border border-white/10 px-2 py-1 text-[10px] text-muted-foreground"
  >
    {result.total_claims} claims · {result.with_related_sources} with sources
  </span>
);

const VerificationTriggerStatus = ({
  isLoading,
  result,
}: Readonly<Pick<VerificationPanelTriggerProps, "isLoading" | "result">>) => (
  <div className="flex items-center gap-2">
    <Link2 aria-hidden="true" className="h-4 w-4" />
    <span className="font-medium">Source Cross-reference</span>
    {result !== null && <VerificationResultBadge result={result} />}
    {isLoading && (
      <span className="inline-flex items-center">
        <Loader2 aria-hidden="true" className="h-4 w-4 animate-spin text-muted-foreground" />
        <span className="sr-only">Cross-referencing sources</span>
      </span>
    )}
  </div>
);

const VerificationChevron = ({ isOpen }: Readonly<{ isOpen: boolean }>) => {
  if (isOpen) {
    return <ChevronUp aria-hidden="true" className="w-4 h-4" />;
  }
  return <ChevronDown aria-hidden="true" className="w-4 h-4" />;
};

const VerificationTriggerButton = (props: Readonly<VerificationPanelTriggerProps>) => (
  <Button variant="ghost" className="w-full flex items-center justify-between p-4 h-auto">
    <VerificationTriggerStatus isLoading={props.isLoading} result={props.result} />
    <VerificationChevron isOpen={props.isOpen} />
  </Button>
);

const VerificationPanelTrigger = (props: Readonly<VerificationPanelTriggerProps>) => (
  <CollapsibleTrigger asChild>
    <VerificationTriggerButton
      isLoading={props.isLoading}
      isOpen={props.isOpen}
      result={props.result}
    />
  </CollapsibleTrigger>
);

export { VerificationPanelTrigger };
