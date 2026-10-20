import { AlertTriangle, Link2, Loader2 } from "lucide-react";
import { CollapsibleContent } from "@/components/ui/collapsible";
import { Button } from "@/components/ui/button";
import { hasText } from "@/lib/utils";
import { VerificationResults } from "./verification-panel-claims";
import type { VerificationPanelContentProps } from "./verification-panel-types";

const RunVerificationButton = ({
  disabled,
  onRunVerification,
}: Readonly<{ disabled: boolean; onRunVerification: () => void }>) => (
  <Button type="button" onClick={onRunVerification} disabled={disabled} size="sm">
    <Link2 aria-hidden="true" className="w-4 h-4 mr-2" />
    Cross-reference Sources
  </Button>
);

const VerificationEmptyState = ({
  mainAnswer,
  onRunVerification,
}: Readonly<Pick<VerificationPanelContentProps, "mainAnswer" | "onRunVerification">>) => (
  <div className="text-center py-4">
    <p className="text-sm text-muted-foreground mb-3">Find related sources for research claims</p>
    <RunVerificationButton
      onRunVerification={onRunVerification}
      disabled={!mainAnswer || mainAnswer.length < 50}
    />
  </div>
);

const VerificationLoadingState = () => (
  <output className="flex items-center justify-center py-8">
    <Loader2 aria-hidden="true" className="w-6 h-6 animate-spin text-muted-foreground" />
    <span className="ml-2 text-sm text-muted-foreground">Cross-referencing sources…</span>
  </output>
);

const VerificationErrorState = ({ error }: Readonly<{ error: string }>) => (
  <div className="flex items-center gap-2 p-3 bg-destructive/10 rounded-md text-destructive text-sm">
    <AlertTriangle className="w-4 h-4 flex-shrink-0" />
    <span>{error}</span>
  </div>
);

const VerificationInitialState = (props: Readonly<VerificationPanelContentProps>) => {
  if (props.result !== null || props.isLoading || hasText(props.error)) {
    return null;
  }
  return (
    <VerificationEmptyState
      mainAnswer={props.mainAnswer}
      onRunVerification={props.onRunVerification}
    />
  );
};

const VerificationResultState = (props: Readonly<VerificationPanelContentProps>) => {
  if (props.result === null) {
    return null;
  }
  if (props.result.verified_claims.length === 0) {
    return (
      <output className="text-sm text-muted-foreground">
        No claim details were returned for cross-reference.
      </output>
    );
  }
  return (
    <VerificationResults
      expandedClaims={props.expandedClaims}
      isLoading={props.isLoading}
      onRunVerification={props.onRunVerification}
      onToggleClaim={props.onToggleClaim}
      result={props.result}
    />
  );
};

const VerificationContentFrame = (props: Readonly<VerificationPanelContentProps>) => (
  <div className="px-4 pb-4 space-y-4">
    <VerificationInitialState
      error={props.error}
      expandedClaims={props.expandedClaims}
      isLoading={props.isLoading}
      mainAnswer={props.mainAnswer}
      onRunVerification={props.onRunVerification}
      onToggleClaim={props.onToggleClaim}
      result={props.result}
    />
    {props.isLoading && <VerificationLoadingState />}
    {hasText(props.error) && <VerificationErrorState error={props.error} />}
    <VerificationResultState
      error={props.error}
      expandedClaims={props.expandedClaims}
      isLoading={props.isLoading}
      mainAnswer={props.mainAnswer}
      onRunVerification={props.onRunVerification}
      onToggleClaim={props.onToggleClaim}
      result={props.result}
    />
  </div>
);

const VerificationPanelContent = (props: Readonly<VerificationPanelContentProps>) => (
  <CollapsibleContent>
    <VerificationContentFrame
      error={props.error}
      expandedClaims={props.expandedClaims}
      isLoading={props.isLoading}
      mainAnswer={props.mainAnswer}
      onRunVerification={props.onRunVerification}
      onToggleClaim={props.onToggleClaim}
      result={props.result}
    />
  </CollapsibleContent>
);

export { VerificationPanelContent };
