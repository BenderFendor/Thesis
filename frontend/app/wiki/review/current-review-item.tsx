import { useCallback, useEffect, useRef, useState } from "react";
import type { SyntheticEvent } from "react";
import { Check, CircleHelp, Loader2, SkipForward, X } from "lucide-react";
import type { EvidenceAttachment, ReviewDecision, ReviewEvidenceSourceClass, ReviewItem } from "@/lib/api";
import type { DeepReadonly } from "@/lib/deep-readonly";
import { ReviewPayload, ReviewPolicyGates } from "./review-queue-details";
import { QueueProblem } from "./review-queue-ui";

type ReviewStatus = ReviewDecision["status"];
type EvidenceInput = DeepReadonly<{ excerpt: string; source_class: ReviewEvidenceSourceClass; url: string }>;
type ValueChangeEvent = Readonly<{ currentTarget: Readonly<{ value: string }> }>;
type SubmitEvent = Readonly<Pick<SyntheticEvent, "preventDefault">>;

const EVIDENCE_SOURCE_CLASS_LABELS = {
  article_structured_data: "Article structured data",
  audited_statement: "Audited statement",
  court_record: "Court record",
  government_record: "Government record",
  own_site: "Own site",
  registry_filing: "Registry filing",
  third_party_assessment: "Third-party assessment",
} as const satisfies Readonly<Record<ReviewEvidenceSourceClass, string>>;
const EVIDENCE_SOURCE_CLASS_OPTIONS: readonly Readonly<{ label: string; value: ReviewEvidenceSourceClass }>[] = [
  { label: EVIDENCE_SOURCE_CLASS_LABELS.government_record, value: "government_record" },
  { label: EVIDENCE_SOURCE_CLASS_LABELS.registry_filing, value: "registry_filing" },
  { label: EVIDENCE_SOURCE_CLASS_LABELS.court_record, value: "court_record" },
  { label: EVIDENCE_SOURCE_CLASS_LABELS.audited_statement, value: "audited_statement" },
  { label: EVIDENCE_SOURCE_CLASS_LABELS.own_site, value: "own_site" },
  { label: EVIDENCE_SOURCE_CLASS_LABELS.article_structured_data, value: "article_structured_data" },
  { label: EVIDENCE_SOURCE_CLASS_LABELS.third_party_assessment, value: "third_party_assessment" },
];

const parseReviewEvidenceSourceClass = (value: string): ReviewEvidenceSourceClass | null =>
  EVIDENCE_SOURCE_CLASS_OPTIONS.find((option) => option.value === value)?.value ?? null;

const EvidenceSourceClassOptions = () => (
  <>
    {EVIDENCE_SOURCE_CLASS_OPTIONS.map((option) => (
      <option key={option.value} value={option.value}>{option.label}</option>
    ))}
  </>
);

const EvidenceUrlField = ({ onChange: handleChange, value }: Readonly<{
  onChange: (event: ValueChangeEvent) => void;
  value: string;
}>) => {
  const inputRef = useRef<HTMLInputElement>(null);
  useEffect(() => { inputRef.current?.focus(); }, []);
  return (
    <div>
      <label className="mb-1 block text-xs text-muted-foreground" htmlFor="review-evidence-url">Evidence URL</label>
      <input ref={inputRef} autoComplete="url" className="h-10 w-full rounded-md border border-white/15 bg-zinc-950 px-3 text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary" id="review-evidence-url" onChange={handleChange} required type="url" value={value} />
    </div>
  );
};

const EvidenceSourceClassSelect = (props: Readonly<{ onChange: (event: ValueChangeEvent) => void; value: ReviewEvidenceSourceClass }>) => (
  <select className="h-10 w-full rounded-md border border-white/15 bg-zinc-950 px-3 text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary" id="review-evidence-class" onChange={props.onChange} value={props.value}>
    <EvidenceSourceClassOptions />
  </select>
);

const EvidenceSourceClassField = (props: Readonly<{ onChange: (event: ValueChangeEvent) => void; value: ReviewEvidenceSourceClass }>) => (
  <div>
    <label className="mb-1 block text-xs text-muted-foreground" htmlFor="review-evidence-class">Source class</label>
    <EvidenceSourceClassSelect onChange={props.onChange} value={props.value} />
  </div>
);

const EvidenceExcerptField = (props: Readonly<{ onChange: (event: ValueChangeEvent) => void; value: string }>) => (
  <div>
    <label className="mb-1 block text-xs text-muted-foreground" htmlFor="review-evidence-excerpt">Exact excerpt from fetched page</label>
    <textarea className="min-h-28 w-full rounded-md border border-white/15 bg-zinc-950 p-3 text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary" id="review-evidence-excerpt" maxLength={4000} onChange={props.onChange} required value={props.value} />
    <p className="mt-1 text-right text-xs text-muted-foreground">{props.value.length}/4000 characters</p>
  </div>
);

const AttachmentSuccess = (props: DeepReadonly<{ result: Readonly<EvidenceAttachment> }>) => (
  <output className="block rounded-md border border-emerald-400/20 bg-emerald-950/20 p-3 text-sm">
    <p>Evidence was captured and linked to claim {props.result.claim_id}; it remains subject to review and policy gates.</p>
    <p className="mt-1 break-all text-xs text-muted-foreground">{props.result.source_url} → {props.result.final_url}</p>
    <p className="mt-1 break-all text-xs text-muted-foreground">
      {props.result.source_class} · snapshot {props.result.snapshot_id} · SHA-256 {props.result.sha256} · observation {props.result.observation_id}
    </p>
    {props.result.policy_failure !== null && <p className="mt-1 text-amber-100">Policy gate: {props.result.policy_failure}</p>}
  </output>
);

const EvidenceFormFeedback = (props: DeepReadonly<{ error: Readonly<Error> | null; operatorConfigured: boolean; result: Readonly<EvidenceAttachment> | null }>) => (
  <>
    {!props.operatorConfigured && <QueueProblem title="Review operator is not configured" detail="Set SCOOP_OPERATOR on the API before attaching evidence or recording decisions." />}
    {props.error !== null && <QueueProblem title="Evidence could not be attached" detail={props.error.message} role="alert" />}
    {props.result !== null && <AttachmentSuccess result={props.result} />}
  </>
);

const EvidenceSubmitIndicator = (props: DeepReadonly<{ isPending: boolean }>) => {
  if (props.isPending) {
    return <Loader2 aria-hidden="true" className="h-4 w-4 animate-spin" />;
  }
  return <Check aria-hidden="true" className="h-4 w-4" />;
};

const EvidenceSubmitButton = (props: DeepReadonly<{ excerpt: string; isPending: boolean; operatorConfigured: boolean }>) => {
  let label = "Fetch and attach evidence";
  if (props.isPending) {
    label = "Fetching and attaching…";
  }
  return (
    <button className="inline-flex h-10 items-center gap-2 rounded-md bg-primary px-4 text-sm font-medium text-primary-foreground disabled:cursor-not-allowed disabled:opacity-50" disabled={!props.operatorConfigured || props.isPending || props.excerpt.trim().length === 0} type="submit">
      <EvidenceSubmitIndicator isPending={props.isPending} />
      {label}
    </button>
  );
};

const CloseEvidenceButton = (props: DeepReadonly<{ onClick: () => void }>) => (
  <button aria-label="Close evidence form" className="rounded-md p-2 text-muted-foreground hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary" onClick={props.onClick} type="button">
    <X aria-hidden="true" className="h-4 w-4" />
  </button>
);

const EvidenceFormHeading = (props: DeepReadonly<{ onClose: () => void }>) => (
  <div className="flex items-center justify-between gap-3">
    <h3 id="attach-evidence-title" className="font-serif text-lg">Attach claim evidence</h3>
    <CloseEvidenceButton onClick={props.onClose} />
  </div>
);

type EvidenceFormBodyProps = DeepReadonly<{
  excerpt: string;
  onExcerptChange: (event: ValueChangeEvent) => void;
  onSourceClassChange: (event: ValueChangeEvent) => void;
  onSubmit: (event: SubmitEvent) => void;
  onUrlChange: (event: ValueChangeEvent) => void;
  isPending: boolean;
  error: Readonly<Error> | null;
  operatorConfigured: boolean;
  result: Readonly<EvidenceAttachment> | null;
  sourceClass: ReviewEvidenceSourceClass;
  url: string;
}>;

const EvidenceFormBody = (props: EvidenceFormBodyProps) => (
  <form className="mt-4 space-y-3" onSubmit={props.onSubmit}>
    <EvidenceUrlField onChange={props.onUrlChange} value={props.url} />
    <EvidenceSourceClassField onChange={props.onSourceClassChange} value={props.sourceClass} />
    <EvidenceExcerptField onChange={props.onExcerptChange} value={props.excerpt} />
    <EvidenceFormFeedback error={props.error} operatorConfigured={props.operatorConfigured} result={props.result} />
    <EvidenceSubmitButton excerpt={props.excerpt} isPending={props.isPending} operatorConfigured={props.operatorConfigured} />
  </form>
);

type EvidenceAttachmentFormProps = DeepReadonly<{
  isClaim: boolean;
  open: boolean;
  operatorConfigured: boolean;
  onClose: () => void;
  onAttach: (value: EvidenceInput) => void;
  isPending: boolean;
  result: Readonly<EvidenceAttachment> | null;
  error: Readonly<Error> | null;
}>;

type EvidenceFormState = DeepReadonly<{
  excerpt: string;
  handleExcerptChange: (event: ValueChangeEvent) => void;
  handleSourceClassChange: (event: ValueChangeEvent) => void;
  handleSubmit: (event: SubmitEvent) => void;
  handleUrlChange: (event: ValueChangeEvent) => void;
  sourceClass: ReviewEvidenceSourceClass;
  url: string;
}>;

const useEvidenceFormState = (onAttach: (value: EvidenceInput) => void): EvidenceFormState => {
  const [url, setUrl] = useState("");
  const [sourceClass, setSourceClass] = useState<ReviewEvidenceSourceClass>("government_record");
  const [excerpt, setExcerpt] = useState("");
  const handleSubmit = useCallback((event: SubmitEvent) => {
    event.preventDefault();
    onAttach({ excerpt, source_class: sourceClass, url });
  }, [excerpt, onAttach, sourceClass, url]);
  const handleUrlChange = useCallback((event: ValueChangeEvent) => {
    setUrl(event.currentTarget.value);
  }, []);
  const handleExcerptChange = useCallback((event: ValueChangeEvent) => {
    setExcerpt(event.currentTarget.value);
  }, []);
  const handleSourceClassChange = useCallback((event: ValueChangeEvent) => {
    const value = parseReviewEvidenceSourceClass(event.currentTarget.value);
    if (value !== null) {
      setSourceClass(value);
    }
  }, []);
  return {
    excerpt,
    handleExcerptChange,
    handleSourceClassChange,
    handleSubmit,
    handleUrlChange,
    sourceClass,
    url,
  };
};

const EvidenceAttachmentForm = (props: EvidenceAttachmentFormProps) => {
  const isOpen = props.isClaim && props.open;
  const formState = useEvidenceFormState(props.onAttach);
  if (!isOpen) {
    return null;
  }
  return (
    <section aria-labelledby="attach-evidence-title" className="rounded-xl border border-sky-200/20 bg-sky-950/10 p-4">
      <EvidenceFormHeading onClose={props.onClose} />
      <p className="mt-1 text-xs leading-5 text-muted-foreground">The server fetches and snapshots this URL. The excerpt must exactly match text extracted from the fetched page; requests use safe server-side retrieval. PDF text extraction is not configured; attach HTML or plain-text evidence.</p>
      <EvidenceFormBody
        excerpt={formState.excerpt}
        onExcerptChange={formState.handleExcerptChange}
        onSourceClassChange={formState.handleSourceClassChange}
        onSubmit={formState.handleSubmit}
        onUrlChange={formState.handleUrlChange}
        isPending={props.isPending}
        error={props.error}
        operatorConfigured={props.operatorConfigured}
        result={props.result}
        sourceClass={formState.sourceClass}
        url={formState.url}
      />
    </section>
  );
};

const CurrentReviewItemMetadata = (props: DeepReadonly<{ item: Readonly<ReviewItem> }>) => (
  <div>
    <p className="font-mono text-[10px] uppercase tracking-widest text-muted-foreground">{props.item.kind.replaceAll("_", " ")} · item {props.item.id}</p>
    <h2 id="current-review-title" className="mt-1 break-words font-serif text-xl">{props.item.subject_key}</h2>
    <p className="mt-1 text-xs text-muted-foreground">Impact: {props.item.impact}</p>
  </div>
);

const CurrentReviewItemHeader = (props: DeepReadonly<{ item: Readonly<ReviewItem>; index: number; total: number }>) => (
  <header className="flex flex-wrap items-start justify-between gap-3">
    <CurrentReviewItemMetadata item={props.item} />
    <span className="rounded-full border border-white/10 px-3 py-1 font-mono text-[10px] uppercase tracking-widest text-muted-foreground">{props.index + 1} of {props.total}</span>
  </header>
);

const QidOptionItems = (props: DeepReadonly<{ qids: readonly string[] }>) => (
  <>
    <option value="">Select a returned candidate</option>
    {props.qids.map((qid) => <option key={qid} value={qid}>{qid}</option>)}
  </>
);

const QidCandidateSelect = (props: Readonly<{ onChange: (event: ValueChangeEvent) => void; qids: readonly string[]; selectedQid: string }>) => (
  <>
    <label className="mb-1 block text-xs text-muted-foreground" htmlFor="review-qid-choice">Choose a candidate QID to accept</label>
    <select className="h-10 w-full rounded-md border border-white/15 bg-zinc-950 px-3 text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary" id="review-qid-choice" onChange={props.onChange} value={props.selectedQid}>
      <QidOptionItems qids={props.qids} />
    </select>
  </>
);

const QidChoice = (props: Readonly<{ qids: readonly string[]; selectedQid: string; onChange: (event: ValueChangeEvent) => void }>) => {
  if (props.qids.length === 0) {
    return <output className="block text-sm text-amber-100">No candidate QIDs were returned; acceptance is unavailable for this item.</output>;
  }
  return (
    <div>
      <QidCandidateSelect onChange={props.onChange} qids={props.qids} selectedQid={props.selectedQid} />
    </div>
  );
};

const DecisionButtons = (props: DeepReadonly<{ disabled: boolean; onDecision: (status: ReviewStatus) => void; acceptDisabled: boolean }>) => {
  const { onDecision } = props;
  const accept = useCallback(() => {
    onDecision("accepted");
  }, [onDecision]);
  const reject = useCallback(() => {
    onDecision("rejected");
  }, [onDecision]);
  const unsure = useCallback(() => {
    onDecision("unsure");
  }, [onDecision]);
  return (
    <>
      <button aria-keyshortcuts="A" className="inline-flex h-10 items-center gap-2 rounded-md bg-emerald-800 px-4 text-sm font-medium text-white hover:bg-emerald-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary disabled:opacity-50" disabled={props.disabled || props.acceptDisabled} onClick={accept} type="button">
        <Check aria-hidden="true" className="h-4 w-4" /> Accept <kbd className="ml-1 text-xs opacity-75">A</kbd>
      </button>
      <button aria-keyshortcuts="R" className="inline-flex h-10 items-center gap-2 rounded-md border border-red-400/30 px-4 text-sm font-medium text-red-200 hover:bg-red-950/30 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary disabled:opacity-50" disabled={props.disabled} onClick={reject} type="button">
        <X aria-hidden="true" className="h-4 w-4" /> Reject <kbd className="ml-1 text-xs opacity-75">R</kbd>
      </button>
      <button aria-keyshortcuts="U" className="inline-flex h-10 items-center gap-2 rounded-md border border-white/15 px-4 text-sm hover:bg-white/5 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary disabled:opacity-50" disabled={props.disabled} onClick={unsure} type="button">
        <CircleHelp aria-hidden="true" className="h-4 w-4" /> Unsure <kbd className="ml-1 text-xs opacity-75">U</kbd>
      </button>
    </>
  );
};

const EvidenceToggleButton = (props: DeepReadonly<{ onClick: () => void }>) => (
  <button aria-keyshortcuts="S" className="inline-flex h-10 items-center gap-2 rounded-md border border-white/15 px-4 text-sm hover:bg-white/5 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary" onClick={props.onClick} type="button">
    Attach evidence <kbd className="ml-1 text-xs opacity-75">S</kbd>
  </button>
);

const NextItemButton = (props: DeepReadonly<{ canLoadNext: boolean; onClick: () => void }>) => (
  <button aria-keyshortcuts="N" className="inline-flex h-10 items-center gap-2 rounded-md border border-white/15 px-4 text-sm hover:bg-white/5 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary disabled:opacity-50" disabled={!props.canLoadNext} onClick={props.onClick} type="button">
    Next item <SkipForward aria-hidden="true" className="h-4 w-4" /> <kbd className="text-xs opacity-75">N</kbd>
  </button>
);

const CurrentReviewActions = (props: DeepReadonly<{ acceptDisabled: boolean; canLoadNext: boolean; decisionDisabled: boolean; isClaim: boolean; onDecision: (status: ReviewStatus) => void; onLoadNext: () => void; onToggleEvidence: () => void }>) => (
  <div className="flex flex-wrap gap-2 border-t border-white/10 pt-4">
    <DecisionButtons acceptDisabled={props.acceptDisabled} disabled={props.decisionDisabled} onDecision={props.onDecision} />
    {props.isClaim && <EvidenceToggleButton onClick={props.onToggleEvidence} />}
    <NextItemButton canLoadNext={props.canLoadNext} onClick={props.onLoadNext} />
  </div>
);

const DecisionFeedback = (props: DeepReadonly<{ message: string | null }>) => {
  if (props.message === null) {
    return null;
  }
  return <output className="block rounded-md border border-emerald-400/20 bg-emerald-950/20 p-3 text-sm">{props.message}</output>;
};

type CurrentReviewItemProps = DeepReadonly<{
  item: Readonly<ReviewItem>;
  index: number;
  total: number;
  operatorConfigured: boolean;
  decisionPending: boolean;
  selectedQid: string;
  qids: readonly string[];
  onQidChange: (qid: string) => void;
  onDecision: (status: ReviewStatus) => void;
  onToggleEvidence: () => void;
  onLoadNext: () => void;
  canLoadNext: boolean;
  evidenceOpen: boolean;
  evidencePending: boolean;
  evidenceResult: Readonly<EvidenceAttachment> | null;
  evidenceError: Readonly<Error> | null;
  onAttach: (value: EvidenceInput) => void;
  onCloseEvidence: () => void;
  message: string | null;
  error: Readonly<Error> | null;
}>;
const CurrentReviewItemQidChoice = (props: DeepReadonly<{
  itemKind: string;
  onChange: (event: ValueChangeEvent) => void;
  qids: readonly string[];
  selectedQid: string;
}>) => {
  if (props.itemKind !== "qid_match") {
    return null;
  }
  return <QidChoice onChange={props.onChange} qids={props.qids} selectedQid={props.selectedQid} />;
};

const CurrentReviewItemFeedback = (props: DeepReadonly<{
  error: Readonly<Error> | null;
  message: string | null;
  operatorConfigured: boolean;
}>) => (
  <>
    <DecisionFeedback message={props.message} />
    {props.error !== null && <QueueProblem title="Decision could not be recorded" detail={props.error.message} role="alert" />}
    {!props.operatorConfigured && <QueueProblem title="Review operator is not configured" detail="This endpoint is loopback-only and requires SCOOP_OPERATOR before it can record decisions." />}
  </>
);

type CurrentReviewItemSectionProps = DeepReadonly<{ state: CurrentReviewItemProps }>;

const CurrentReviewItemContent = (props: CurrentReviewItemSectionProps) => {
  const state = props.state;
  const { onQidChange } = state;
  const handleQidChange = useCallback((event: ValueChangeEvent) => {
    onQidChange(event.currentTarget.value);
  }, [onQidChange]);
  return (
    <>
      <CurrentReviewItemHeader index={state.index} item={state.item} total={state.total} />
      <ReviewPayload item={state.item} />
      <ReviewPolicyGates item={state.item} />
      <CurrentReviewItemQidChoice
        itemKind={state.item.kind}
        onChange={handleQidChange}
        qids={state.qids}
        selectedQid={state.selectedQid}
      />
      <CurrentReviewItemFeedback
        error={state.error}
        message={state.message}
        operatorConfigured={state.operatorConfigured}
      />
    </>
  );
};

const CurrentReviewItemActionPanel = (props: CurrentReviewItemSectionProps) => {
  const state = props.state;
  const {
    onAttach: handleAttach,
    onCloseEvidence: handleCloseEvidence,
    onDecision: handleDecision,
    onLoadNext: handleLoadNext,
    onToggleEvidence: handleToggleEvidence,
  } = state;
  const acceptedNeedsChoice = state.item.kind === "qid_match";
  const isClaim = state.item.kind === "claim";
  return (
    <>
      <CurrentReviewActions
        acceptDisabled={acceptedNeedsChoice && state.selectedQid.length === 0}
        canLoadNext={state.canLoadNext}
        decisionDisabled={!state.operatorConfigured || state.decisionPending}
        isClaim={isClaim}
        onDecision={handleDecision}
        onLoadNext={handleLoadNext}
        onToggleEvidence={handleToggleEvidence}
      />
      <EvidenceAttachmentForm
        error={state.evidenceError}
        isClaim={isClaim}
        isPending={state.evidencePending}
        onAttach={handleAttach}
        onClose={handleCloseEvidence}
        open={state.evidenceOpen}
        operatorConfigured={state.operatorConfigured}
        result={state.evidenceResult}
      />
    </>
  );
};

const CurrentReviewItem = (props: CurrentReviewItemProps) => (
  <article aria-labelledby="current-review-title" className="space-y-4 rounded-xl border border-white/10 bg-background/50 p-4 sm:p-6">
    <CurrentReviewItemContent state={props} />
    <CurrentReviewItemActionPanel state={props} />
  </article>
);

export { CurrentReviewItem };
