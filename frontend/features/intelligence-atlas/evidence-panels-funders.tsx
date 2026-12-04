import type { ReactElement } from "react";
import { Panel } from "@/features/wiki/ui/wiki-primitives";
import type { EntityFundersResponse } from "@/lib/api";
import type { DeepReadonly } from "@/lib/deep-readonly";
import { formatAmount, formatSignalKind, optionalText } from "./evidence-panel-helpers";

interface EntityFundersPanelProps {
  readonly data: DeepReadonly<EntityFundersResponse> | undefined;
  readonly error: Readonly<Error> | null;
  readonly isLoading: boolean;
}

const FunderEvidenceLink = (
  props: Readonly<{ evidence: DeepReadonly<EntityFundersResponse["funders"][number]["evidence"][number]> }>,
): ReactElement => (
  <li>
    <a
      className="text-sky-300 underline-offset-2 hover:underline"
      href={props.evidence.source_url}
      rel="noreferrer"
      target="_blank"
    >
      {props.evidence.source_class} evidence
    </a>
    {optionalText(props.evidence.excerpt) && (
      <blockquote className="mt-1 border-l border-white/15 pl-2 text-xs text-muted-foreground">
        {props.evidence.excerpt}
      </blockquote>
    )}
  </li>
);

type Funder = EntityFundersResponse["funders"][number];

const CHIP_CLASS = "rounded-full border border-white/10 px-2 py-1";

const describeFunderAmount = (funder: DeepReadonly<Funder>): string => {
  let text = "Amount not recorded";
  if (funder.amount !== null) {
    text = formatAmount(funder.amount, funder.currency);
  }
  if (optionalText(funder.period)) {
    text += ` · ${funder.period}`;
  }
  return text;
};

const getAcceptedLabel = (accepted: boolean): string => {
  if (accepted) {
    return "accepted";
  }
  return "not accepted";
};

const FunderIdentity = (props: Readonly<{ funder: DeepReadonly<Funder> }>): ReactElement => (
  <div>
    <div className="font-serif">{props.funder.entity_name}</div>
    <p className="mt-1 text-sm text-muted-foreground">{describeFunderAmount(props.funder)}</p>
  </div>
);

const FunderChips = (props: Readonly<{ funder: DeepReadonly<Funder> }>): ReactElement => (
  <div className="flex flex-wrap gap-2 font-mono text-xs uppercase tracking-widest">
    <span className={CHIP_CLASS}>{props.funder.tier}</span>
    <span className={CHIP_CLASS}>{getAcceptedLabel(props.funder.accepted)}</span>
  </div>
);

const FunderEvidenceList = (props: Readonly<{ funder: DeepReadonly<Funder> }>): ReactElement | null => {
  if (props.funder.evidence.length === 0) {
    return null;
  }
  return (
    <ul className="mt-3 space-y-2 border-t border-white/5 pt-3 text-xs">
      {props.funder.evidence.map((evidence) => (
        <FunderEvidenceLink key={evidence.snapshot_id} evidence={evidence} />
      ))}
    </ul>
  );
};

const FunderRow = (props: Readonly<{ funder: DeepReadonly<Funder> }>): ReactElement => (
  <li className="rounded-xl border border-white/5 bg-black/20 p-4">
    <div className="flex flex-wrap items-start justify-between gap-3">
      <FunderIdentity funder={props.funder} />
      <FunderChips funder={props.funder} />
    </div>
    {optionalText(props.funder.purpose) && (
      <p className="mt-2 text-sm text-muted-foreground">Purpose: {props.funder.purpose}</p>
    )}
    <FunderEvidenceList funder={props.funder} />
  </li>
);

const UnavailableFundingChecks = (
  props: Readonly<{ unavailable: DeepReadonly<EntityFundersResponse["unavailable"]> }>,
): ReactElement | null => {
  if (props.unavailable.length === 0) {
    return null;
  }

  return (
    <ul aria-label="Unavailable funding checks" className="space-y-1 text-xs text-muted-foreground">
      {props.unavailable.map((item) => (
        <li key={`${item.kind}-${item.reason}`}>{formatSignalKind(item.kind)} unavailable: {item.reason}</li>
      ))}
    </ul>
  );
};

const FunderResults = (props: Readonly<{ data: DeepReadonly<EntityFundersResponse> }>): ReactElement => {
  if (props.data.funders.length === 0) {
    return (
      <p className="rounded-xl border border-white/5 bg-black/20 p-4 text-sm text-muted-foreground">
        No funder relationships are recorded. This does not establish that the entity has no funders.
      </p>
    );
  }

  return (
    <ul className="space-y-2">
      {props.data.funders.map((funder) => (
        <FunderRow key={funder.claim_id} funder={funder} />
      ))}
    </ul>
  );
};

const EntityFundersPanelBody = (props: EntityFundersPanelProps): ReactElement => {
  if (props.isLoading) {
    return <output className="block text-sm text-muted-foreground">Loading funder records…</output>;
  }
  if (props.error !== null) {
    return <p className="text-sm text-status-warn">Funder records unavailable: {props.error.message}</p>;
  }
  if (props.data === undefined) {
    return <p className="text-sm text-muted-foreground">Funder records are unavailable.</p>;
  }

  return (
    <div className="space-y-3">
      <FunderResults data={props.data} />
      <UnavailableFundingChecks unavailable={props.data.unavailable} />
    </div>
  );
};

const EntityFundersPanel = (props: EntityFundersPanelProps): ReactElement => (
  <Panel title="Funders" eyebrow="Recorded relationships and supporting evidence">
    <EntityFundersPanelBody data={props.data} error={props.error} isLoading={props.isLoading} />
  </Panel>
);

export { EntityFundersPanel };
