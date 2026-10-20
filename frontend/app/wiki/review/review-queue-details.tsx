import { API_BASE_URL } from "@/lib/api";
import { ArrowRightLeft, ExternalLink } from "lucide-react";
import type { ApiJsonValue, ReviewItem } from "@/lib/api";
import { ApiJsonValueSchema } from "@/lib/api/response-schemas";
import { z } from "zod";
import type { DeepReadonly } from "@/lib/deep-readonly";
import { useMemo } from "react";

type ReviewPayloadData = DeepReadonly<ReviewItem["payload"]>;
type ReviewPayloadValue = DeepReadonly<ApiJsonValue> | undefined;
const ReviewRecordSchema = z.record(z.string(), ApiJsonValueSchema);
type ReviewRecord = DeepReadonly<z.infer<typeof ReviewRecordSchema>>;

const readString = (value: ReviewPayloadValue): string | null => {
  const parsed = z.string().safeParse(value);
  if (!parsed.success || parsed.data.trim().length === 0) {
    return null;
  }
  return parsed.data;
};

const readRecordArray = (value: ReviewPayloadValue): readonly ReviewRecord[] => {
  const parsed = z.array(ReviewRecordSchema).safeParse(value);
  if (!parsed.success) {
    return [];
  }
  return parsed.data;
};

const DisplayScalarSchema = z.union([z.string(), z.number(), z.boolean()]);
const displayValue = (value: ReviewPayloadValue): string => {
  const scalar = DisplayScalarSchema.safeParse(value);
  if (scalar.success) {
    return String(scalar.data);
  }
  if (value === null || value === undefined) {
    return "Not recorded";
  }
  try {
    return JSON.stringify(value) ?? "Value could not be displayed";
  } catch {
    return "Value could not be displayed";
  }
};

const isHttpUrl = (value: string): boolean => {
  try {
    const url = new URL(value);
    return url.protocol === "https:" || url.protocol === "http:";
  } catch {
    return false;
  }
};

type ReviewFieldValue = DeepReadonly<{ label: string; value: ReviewPayloadValue }>;

const ReviewField = (props: ReviewFieldValue) => (
  <div className="rounded-lg border border-white/5 bg-black/20 p-3">
    <dt className="font-mono text-[10px] uppercase tracking-widest text-muted-foreground">{props.label}</dt>
    <dd className="mt-1 break-words text-sm">{displayValue(props.value)}</dd>
  </div>
);

const ReviewFieldList = (props: DeepReadonly<{ fields: readonly ReviewFieldValue[] }>) => (
  <dl className="grid gap-3 sm:grid-cols-2">
    {props.fields.map((field) => (
      <ReviewField key={field.label} label={field.label} value={field.value} />
    ))}
  </dl>
);

const EvidenceSource = (props: DeepReadonly<{ sourceUrl: string | null }>) => {
  if (props.sourceUrl === null) {
    return <p>Evidence source URL not recorded</p>;
  }
  if (!isHttpUrl(props.sourceUrl)) {
    return <p>{props.sourceUrl}</p>;
  }
  return (
    <a className="inline-flex items-center gap-1 text-sky-200 underline-offset-2 hover:underline" href={props.sourceUrl} rel="noopener noreferrer" target="_blank">
      {props.sourceUrl} <ExternalLink aria-hidden="true" className="h-3 w-3" />
    </a>
  );
};

const EvidenceMetadata = (props: DeepReadonly<{ entry: ReviewRecord; snapshotId: string | null }>) => {
  const sourceClass = readString(props.entry.source_class) ?? "Source class not recorded";
  const sha256 = readString(props.entry.sha256);
  return (
    <p className="mt-1 text-xs text-muted-foreground">
      {sourceClass}
      {props.snapshotId !== null && " · "}
      {sha256 !== null && ` · SHA-256 ${sha256}`}
    </p>
  );
};

const EvidenceSnapshotLink = (props: DeepReadonly<{ snapshotId: string | null }>) => {
  if (props.snapshotId === null) {
    return null;
  }
  const snapshotPath = `${API_BASE_URL}/api/review/snapshots/${encodeURIComponent(props.snapshotId)}`;
  return (
    <a className="mt-1 inline-flex text-xs text-sky-200 underline-offset-2 hover:underline" href={snapshotPath} rel="noopener noreferrer" target="_blank">
      Open stored snapshot {props.snapshotId}
    </a>
  );
};

const EvidenceExcerpt = (props: DeepReadonly<{ excerpt: string | null }>) => {
  if (props.excerpt === null) {
    return null;
  }
  return <blockquote className="mt-2 border-l border-white/20 pl-3 text-sm leading-6 text-muted-foreground">{props.excerpt}</blockquote>;
};

const EvidenceLocator = (props: DeepReadonly<{ locator: string | null }>) => {
  if (props.locator === null) {
    return null;
  }
  return <p className="mt-1 text-xs text-muted-foreground">Locator: {props.locator}</p>;
};

const EvidenceRecord = (props: DeepReadonly<{ entry: ReviewRecord }>) => {
  const sourceUrl = readString(props.entry.source_url) ?? readString(props.entry.snapshot_url);
  const snapshotId = readString(props.entry.snapshot_id);
  const excerpt = readString(props.entry.excerpt);
  const locator = readString(props.entry.locator);
  return (
    <li className="rounded-lg border border-white/5 bg-black/20 p-3 text-sm">
      <EvidenceSource sourceUrl={sourceUrl} />
      <EvidenceMetadata entry={props.entry} snapshotId={snapshotId} />
      <EvidenceSnapshotLink snapshotId={snapshotId} />
      <EvidenceExcerpt excerpt={excerpt} />
      <EvidenceLocator locator={locator} />
    </li>
  );
};

const EvidenceRecords = (props: DeepReadonly<{ evidence: readonly ReviewRecord[] }>) => (
  <ul className="mt-2 space-y-2">
    {props.evidence.map((entry) => (
      <EvidenceRecord entry={entry} key={readString(entry.observation_id) ?? JSON.stringify(entry) ?? "evidence"} />
    ))}
  </ul>
);

const ExistingClaimEvidence = (props: DeepReadonly<{ evidence: readonly ReviewRecord[] }>) => {
  if (props.evidence.length === 0) {
    return (
      <section aria-label="Existing claim evidence">
        <h3 className="font-mono text-[10px] uppercase tracking-widest text-muted-foreground">Existing evidence · 0</h3>
        <p className="mt-2 text-sm text-muted-foreground">No evidence records are attached to this queue item.</p>
      </section>
    );
  }
  return (
    <section aria-label="Existing claim evidence">
      <h3 className="font-mono text-[10px] uppercase tracking-widest text-muted-foreground">Existing evidence · {props.evidence.length}</h3>
      <EvidenceRecords evidence={props.evidence} />
    </section>
  );
};

const ClaimReviewDetails = (props: DeepReadonly<{ payload: ReviewPayloadData }>) => {
  const { payload } = props;
  const fields = useMemo<readonly ReviewFieldValue[]>(() => [
    { label: "Subject", value: payload.subject_entity_id },
    { label: "Predicate", value: payload.predicate },
    { label: "Object entity", value: payload.object_entity_id },
    { label: "Object value", value: payload.object_value },
    { label: "Qualifiers", value: payload.qualifiers },
  ], [payload]);
  const evidence = readRecordArray(payload.evidence);
  return (
    <div className="space-y-4">
      <ReviewFieldList fields={fields} />
      <ExistingClaimEvidence evidence={evidence} />
    </div>
  );
};

const MergeSide = (props: DeepReadonly<{ entityId: ReviewPayloadValue; name: string }>) => (
  <div className="min-w-0 flex-1">
    <p className="font-serif text-lg">{props.name}</p>
    <p className="break-all text-xs text-muted-foreground">{displayValue(props.entityId)}</p>
  </div>
);

const MergeSides = (props: DeepReadonly<{ payload: ReviewPayloadData; leftName: string; rightName: string }>) => (
  <div className="flex flex-wrap items-center gap-3">
    <MergeSide entityId={props.payload.left_entity_id} name={props.leftName} />
    <ArrowRightLeft aria-hidden="true" className="h-5 w-5 text-muted-foreground" />
    <MergeSide entityId={props.payload.right_entity_id} name={props.rightName} />
  </div>
);

const IdentifierRow = (props: DeepReadonly<{ identifier: ReviewRecord }>) => (
  <li>
    {displayValue(props.identifier.entity_id)} · {displayValue(props.identifier.scheme)}: {displayValue(props.identifier.value)}
  </li>
);

const IdentifierList = (props: DeepReadonly<{ identifiers: readonly ReviewRecord[] }>) => {
  if (props.identifiers.length === 0) {
    return <p className="mt-2 text-sm text-muted-foreground">No external identifiers are recorded for this proposal.</p>;
  }
  return (
    <ul className="mt-2 space-y-1 text-sm">
      {props.identifiers.map((identifier) => <IdentifierRow identifier={identifier} key={JSON.stringify(identifier) ?? "identifier"} />)}
    </ul>
  );
};

const EntityMergeDetails = (props: DeepReadonly<{ payload: ReviewPayloadData }>) => {
  const identifiers = readRecordArray(props.payload.identifiers);
  const leftName = readString(props.payload.left_name) ?? displayValue(props.payload.left_entity_id);
  const rightName = readString(props.payload.right_name) ?? displayValue(props.payload.right_entity_id);
  return (
    <section aria-label="Proposed entity merge" className="rounded-lg border border-white/5 bg-black/20 p-4">
      <MergeSides leftName={leftName} payload={props.payload} rightName={rightName} />
      <p className="mt-3 text-xs text-muted-foreground">Proposal: {displayValue(props.payload.proposal)}</p>
      <h3 className="mt-4 font-mono text-[10px] uppercase tracking-widest text-muted-foreground">Recorded identifiers · {identifiers.length}</h3>
      <IdentifierList identifiers={identifiers} />
    </section>
  );
};

const CandidateMetadata = (props: DeepReadonly<{ candidate: ReviewRecord }>) => {
  const label = readString(props.candidate.label);
  const description = readString(props.candidate.description);
  return (
    <>
      {label !== null && <p className="mt-1 text-muted-foreground">{label}</p>}
      {description !== null && <p className="mt-1 text-xs text-muted-foreground">{description}</p>}
    </>
  );
};

const CandidateRow = (props: DeepReadonly<{ candidate: ReviewRecord }>) => (
  <li className="rounded-md border border-white/5 p-3 text-sm">
    <p className="font-medium">{displayValue(props.candidate.qid)}</p>
    <CandidateMetadata candidate={props.candidate} />
  </li>
);

const CandidateChoices = (props: DeepReadonly<{ candidates: readonly ReviewRecord[] }>) => {
  if (props.candidates.length === 0) {
    return <p className="mt-2 text-sm text-muted-foreground">No candidate choices were returned.</p>;
  }
  return (
    <ul className="mt-3 space-y-2">
      {props.candidates.map((candidate) => <CandidateRow candidate={candidate} key={readString(candidate.qid) ?? JSON.stringify(candidate) ?? "candidate"} />)}
    </ul>
  );
};

const CandidateList = (props: DeepReadonly<{ payload: ReviewPayloadData }>) => {
  const candidates = readRecordArray(props.payload.candidates);
  const sourceName = readString(props.payload.source_name) ?? readString(props.payload.domain);
  let sourceText = "Not recorded";
  if (sourceName !== null) {
    sourceText = sourceName;
  }
  return (
    <section aria-label="Identity match candidates" className="rounded-lg border border-white/5 bg-black/20 p-4">
      <p className="text-sm">Source: {sourceText}</p>
      <CandidateChoices candidates={candidates} />
    </section>
  );
};

const AliasReviewDetails = (props: DeepReadonly<{ payload: ReviewPayloadData }>) => {
  const { payload } = props;
  const fields = useMemo<readonly ReviewFieldValue[]>(() => [
    { label: "Low endpoint", value: payload.low },
    { label: "High endpoint", value: payload.high },
    { label: "Similarity score", value: payload.score },
  ], [payload]);
  return (
    <section aria-label="Alias link proposal" className="rounded-lg border border-white/5 bg-black/20 p-4">
      <ReviewFieldList fields={fields} />
      <p className="mt-3 text-xs text-muted-foreground">Reasons: {displayValue(props.payload.reasons)}</p>
    </section>
  );
};

const GenericPayloadFields = (props: DeepReadonly<{ payload: ReviewPayloadData }>) => {
  const { payload } = props;
  const fields = useMemo(() => Object.entries(payload).map(([key, value]) => ({
    label: key.replaceAll("_", " "),
    value,
  })), [payload]);
  return <ReviewFieldList fields={fields} />;
};

const ReviewPayload = (props: DeepReadonly<{ item: Readonly<ReviewItem> }>) => {
  if (props.item.kind === "claim") {
    return <ClaimReviewDetails payload={props.item.payload} />;
  }
  if (props.item.kind === "entity_merge") {
    return <EntityMergeDetails payload={props.item.payload} />;
  }
  if (props.item.kind === "qid_match") {
    return <CandidateList payload={props.item.payload} />;
  }
  if (props.item.kind === "alias_link") {
    return <AliasReviewDetails payload={props.item.payload} />;
  }
  return (
    <section aria-label="Review item payload" className="rounded-lg border border-white/5 bg-black/20 p-4">
      <GenericPayloadFields payload={props.item.payload} />
    </section>
  );
};

const PolicyGateContent = (props: DeepReadonly<{ item: Readonly<ReviewItem> }>) => {
  if (props.item.policy_failure !== null) {
    return <p className="mt-2 text-sm text-amber-100">{props.item.policy_failure}</p>;
  }
  if (props.item.failed_gates.length === 0) {
    return <p className="mt-2 text-sm text-muted-foreground">No policy-gate failure was reported for this item.</p>;
  }
  return (
    <ul className="mt-2 list-disc space-y-1 pl-5 text-sm text-amber-100">
      {props.item.failed_gates.map((gate) => <li key={gate}>{gate}</li>)}
    </ul>
  );
};

const ReviewPolicyGates = (props: DeepReadonly<{ item: Readonly<ReviewItem> }>) => (
  <section aria-label="Policy gate results" className="rounded-lg border border-white/10 bg-black/20 p-4">
    <h3 className="font-mono text-[10px] uppercase tracking-widest text-muted-foreground">Policy gate results</h3>
    <PolicyGateContent item={props.item} />
  </section>
);

export { ReviewPayload, ReviewPolicyGates };
