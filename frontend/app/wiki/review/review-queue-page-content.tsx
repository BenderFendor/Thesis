"use client";

import { useCallback, useMemo } from "react";
import { Loader2, RefreshCw } from "lucide-react";
import { GlobalNavigation } from "@/components/global-navigation";
import type { EvidenceAttachment, ReviewDecision, ReviewEvidenceSourceClass, ReviewItem } from "@/lib/api";
import type { DeepReadonly } from "@/lib/deep-readonly";
import { useReviewQueueState } from "./review-queue-state";
import { CurrentReviewItem } from "./current-review-item";
import { KeyboardHelp, PageHeading, QueueProblem, QueueSummary } from "./review-queue-ui";

type ReviewQueueState = DeepReadonly<{
  attachEvidence: (evidence: Readonly<{ excerpt: string; source_class: ReviewEvidenceSourceClass; url: string }>) => void;
  attachment: Readonly<{ error: Error | null; isPending: boolean }>;
  attachmentResult: Readonly<EvidenceAttachment> | null;
  canLoadNext: boolean;
  currentItem: ReviewItem | null;
  decision: Readonly<{ error: Error | null; isPending: boolean }>;
  decisionMessage: string | null;
  evidenceOpen: boolean;
  items: readonly ReviewItem[];
  kind: string;
  loadNext: () => Promise<void>;
  operatorConfigured: boolean;
  qids: readonly string[];
  queue: Readonly<{
    error: Error | null;
    fetchNextPage: () => Promise<Readonly<{ isError: boolean }>>;
    hasNextPage: boolean | undefined;
    isFetchNextPageError: boolean;
    isFetchingNextPage: boolean;
    isLoading: boolean;
  }>;
  recordDecision: (status: ReviewDecision["status"]) => void;
  selectedIndex: number;
  selectedQid: string;
  setEvidenceOpen: (open: boolean) => void;
  setKind: (kind: string) => void;
  setSelectedQid: (qid: string) => void;
  summary: Readonly<{
    data: Readonly<{ counts: readonly ReviewCount[]; operator_configured: boolean }> | undefined;
    error: Error | null;
    isLoading: boolean;
  }>;
}>;
type ReviewQueuePageActions = DeepReadonly<{
  closeEvidence: () => void;
  handleLoadMore: () => void;
  handleLoadNext: () => void;
  toggleEvidence: () => void;
}>;
type ReviewCount = DeepReadonly<{ count: number; kind: string; status: string }>;

const EMPTY_REVIEW_COUNTS: readonly ReviewCount[] = [];

const useReviewQueuePageActions = (state: ReviewQueueState): ReviewQueuePageActions => {
  const fetchNextPage = state.queue.fetchNextPage;
  const { evidenceOpen, loadNext, setEvidenceOpen } = state;
  const closeEvidence = useCallback(() => {
    setEvidenceOpen(false);
  }, [setEvidenceOpen]);
  const handleLoadMore = useCallback(() => {
    void fetchNextPage();
  }, [fetchNextPage]);
  const handleLoadNext = useCallback(() => {
    void loadNext();
  }, [loadNext]);
  const toggleEvidence = useCallback(() => {
    setEvidenceOpen(!evidenceOpen);
  }, [evidenceOpen, setEvidenceOpen]);
  return { closeEvidence, handleLoadMore, handleLoadNext, toggleEvidence };
};

const QueueSummaryError = (props: DeepReadonly<{ state: ReviewQueueState }>) => {
  const error = props.state.summary.error;
  if (error instanceof Error) {
    return <QueueProblem title="Review summary is unavailable" detail={error.message} role="alert" />;
  }
  return null;
};

const QueueOperatorNotice = (props: DeepReadonly<{ state: ReviewQueueState }>) => {
  if (props.state.operatorConfigured || props.state.summary.data === undefined) {
    return null;
  }
  return <QueueProblem title="Operator is not configured" detail="The review API only records decisions when SCOOP_OPERATOR is set. This page can still display pending items." />;
};

const QueueItemsError = (props: DeepReadonly<{ state: ReviewQueueState }>) => {
  const error = props.state.queue.error;
  if (!(error instanceof Error)) {
    return null;
  }
  return <QueueProblem title="Review items are unavailable" detail={error.message} role="alert" />;
};

const QueueLoadingState = () => (
  <output className="flex items-center justify-center gap-2 rounded-xl border border-white/10 p-8 text-sm text-muted-foreground">
    <Loader2 aria-hidden="true" className="h-5 w-5 animate-spin" />
    Loading review items…
  </output>
);

const LoadMoreItemsButton = (props: DeepReadonly<{ onClick: () => void }>) => (
  <button className="mt-4 rounded-md border border-white/15 px-4 py-2 text-sm hover:bg-white/5" onClick={props.onClick} type="button">Load more</button>
);

const EmptyQueueState = (props: DeepReadonly<{ hasNextPage: boolean; kind: string; onLoadMore: () => void }>) => (
  <div className="rounded-xl border border-white/10 bg-black/20 p-8 text-center">
    <h2 className="font-serif text-xl">No pending items in this queue</h2>
    <p className="mt-2 text-sm text-muted-foreground">The API returned no pending {props.kind.replaceAll("_", " ")} records for this page.</p>
    {props.hasNextPage && <LoadMoreItemsButton onClick={props.onLoadMore} />}
  </div>
);

const ActiveReviewItem = ({ actions, currentItem, state }: DeepReadonly<{ actions: ReviewQueuePageActions; currentItem: ReviewItem; state: ReviewQueueState }>) => {
  const { attachEvidence: handleAttach, recordDecision: handleDecision, setSelectedQid: handleQidChange } = state;
  const { closeEvidence: handleCloseEvidence, toggleEvidence: handleToggleEvidence } = actions;
  return (
    <CurrentReviewItem
      canLoadNext={state.canLoadNext}
      decisionPending={state.decision.isPending}
      error={state.decision.error}
      evidenceError={state.attachment.error}
      evidenceOpen={state.evidenceOpen}
      evidencePending={state.attachment.isPending}
      evidenceResult={state.attachmentResult}
      index={state.selectedIndex}
      item={currentItem}
      message={state.decisionMessage}
      onAttach={handleAttach}
      onCloseEvidence={handleCloseEvidence}
      onDecision={handleDecision}
      onLoadNext={actions.handleLoadNext}
      onQidChange={handleQidChange}
      onToggleEvidence={handleToggleEvidence}
      operatorConfigured={state.operatorConfigured}
      qids={state.qids}
      selectedQid={state.selectedQid}
      total={state.items.length}
    />
  );
};

const QueueItemContent = (props: DeepReadonly<{ actions: ReviewQueuePageActions; state: ReviewQueueState }>) => {
  const { state } = props;
  if (state.queue.isLoading) {
    return <QueueLoadingState />;
  }
  if (state.currentItem === null) {
    return <EmptyQueueState hasNextPage={state.queue.hasNextPage === true} kind={state.kind} onLoadMore={props.actions.handleLoadMore} />;
  }
  return <ActiveReviewItem actions={props.actions} currentItem={state.currentItem} state={state} />;
};

const QueueFetchingIndicator = (props: DeepReadonly<{ isFetching: boolean }>) => {
  if (!props.isFetching) {
    return null;
  }
  return <output className="block text-center text-xs text-muted-foreground">Loading more items…</output>;
};

const ReviewQueueMainColumn = (props: DeepReadonly<{ actions: ReviewQueuePageActions; kinds: readonly string[]; state: ReviewQueueState }>) => {
  const counts = props.state.summary.data?.counts ?? EMPTY_REVIEW_COUNTS;
  const { setKind: handleKindChange } = props.state;
  return (
    <div className="space-y-4">
      <QueueSummaryError state={props.state} />
      <QueueSummary
        counts={counts}
        isLoading={props.state.summary.isLoading}
        kind={props.state.kind}
        kinds={props.kinds}
        onKindChange={handleKindChange}
      />
      <QueueOperatorNotice state={props.state} />
      <QueueItemsError state={props.state} />
      <QueueItemContent actions={props.actions} state={props.state} />
      <QueueFetchingIndicator isFetching={props.state.queue.isFetchingNextPage} />
    </div>
  );
};

const QueueLoadedCount = (props: DeepReadonly<{ count: number }>) => {
  let noun = "items";
  if (props.count === 1) {
    noun = "item";
  }
  return <p className="mt-2 text-sm">{props.count} {noun} loaded on this visit.</p>;
};

const QueueNextPageError = (props: DeepReadonly<{ error: Error | null; isError: boolean }>) => {
  if (!props.isError) {
    return null;
  }
  let message = "Unknown error";
  if (props.error instanceof Error) {
    message = props.error.message;
  }
  return <p className="mt-2 text-xs text-amber-100" role="alert">Could not load the next page: {message}</p>;
};

const LoadNextPageButton = (props: DeepReadonly<{ disabled: boolean; onClick: () => void }>) => (
  <button className="mt-3 inline-flex h-9 items-center gap-2 rounded-md border border-white/15 px-3 text-sm hover:bg-white/5 disabled:opacity-50" disabled={props.disabled} onClick={props.onClick} type="button">
    <RefreshCw aria-hidden="true" className="h-3.5 w-3.5" />
    Load next page
  </button>
);

const QueueNavigation = (props: DeepReadonly<{ actions: ReviewQueuePageActions; state: ReviewQueueState }>) => (
  <section className="rounded-xl border border-white/10 bg-black/20 p-4">
    <h2 className="font-mono text-[10px] uppercase tracking-widest text-muted-foreground">Queue navigation</h2>
    <QueueLoadedCount count={props.state.items.length} />
    <QueueNextPageError error={props.state.queue.error} isError={props.state.queue.isFetchNextPageError} />
    <LoadNextPageButton
      disabled={props.state.queue.hasNextPage !== true || props.state.queue.isFetchingNextPage}
      onClick={props.actions.handleLoadMore}
    />
  </section>
);

const ReviewSafeguards = () => (
  <section className="rounded-xl border border-white/10 bg-black/20 p-4 text-xs leading-5 text-muted-foreground">
    <h2 className="font-mono text-[10px] uppercase tracking-widest">Review safeguards</h2>
    <p className="mt-2">A decision is submitted only for the selected queue item. Accepting identity matches requires choosing a returned candidate. Claim policy-gate failures are displayed from the API response; evidence attachments are fetched and snapshotted before being linked.</p>
  </section>
);

const ReviewQueueSidebar = (props: DeepReadonly<{ actions: ReviewQueuePageActions; state: ReviewQueueState }>) => (
  <aside className="space-y-4">
    <KeyboardHelp />
    <QueueNavigation actions={props.actions} state={props.state} />
    <ReviewSafeguards />
  </aside>
);

const ReviewQueueGrid = (props: DeepReadonly<{ actions: ReviewQueuePageActions; kinds: readonly string[]; state: ReviewQueueState }>) => (
  <main className="mx-auto grid max-w-7xl gap-5 px-4 py-6 xl:grid-cols-[minmax(0,1fr)_18rem]">
    <ReviewQueueMainColumn actions={props.actions} kinds={props.kinds} state={props.state} />
    <ReviewQueueSidebar actions={props.actions} state={props.state} />
  </main>
);

const ReviewQueueColumn = (props: DeepReadonly<{ actions: ReviewQueuePageActions; kinds: readonly string[]; state: ReviewQueueState }>) => (
  <div className="min-w-0 flex-1">
    <PageHeading />
    <ReviewQueueGrid actions={props.actions} kinds={props.kinds} state={props.state} />
  </div>
);

const ReviewQueueScaffold = (props: DeepReadonly<{ actions: ReviewQueuePageActions; kinds: readonly string[]; state: ReviewQueueState }>) => (
  <div className="flex min-h-screen bg-background text-foreground">
    <GlobalNavigation />
    <ReviewQueueColumn actions={props.actions} kinds={props.kinds} state={props.state} />
  </div>
);

const ReviewQueuePage = () => {
  const state = useReviewQueueState();
  const kinds = useMemo(() => {
    const summaryKinds = state.summary.data?.counts.map((entry) => entry.kind) ?? [];
    return [...new Set(["claim", "entity_merge", "alias_link", "qid_match", ...summaryKinds])];
  }, [state.summary.data?.counts]);
  const actions = useReviewQueuePageActions(state);
  return <ReviewQueueScaffold actions={actions} kinds={kinds} state={state} />;
};

export default ReviewQueuePage;
