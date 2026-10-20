import { useCallback, useMemo, useState } from "react";
import type { Dispatch, SetStateAction } from "react";
import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type {
  InfiniteData,
  QueryClient,
  UseInfiniteQueryResult,
  UseQueryResult,
} from "@tanstack/react-query";
import { z } from "zod";
import { ApiJsonValueSchema } from "@/lib/api/response-schemas";
import {
  attachReviewEvidence,
  decideReviewItem,
  fetchReviewItems,
  fetchReviewSummary,
} from "@/lib/api";
import type {
  ApiJsonValue,
  EvidenceAttachment,
  ReviewDecision,
  ReviewEvidenceSourceClass,
  ReviewItem,
  ReviewItems,
  ReviewSummary,
} from "@/lib/api";
import type { DeepReadonly } from "@/lib/deep-readonly";
import { useReviewQueueKeyboard } from "./review-queue-keyboard";

const PAGE_SIZE = 50;
const REVIEW_RECORD_SCHEMA = z.record(z.string(), ApiJsonValueSchema);
type ReviewStatus = ReviewDecision["status"];
type ReviewPayloadRecord = DeepReadonly<z.infer<typeof REVIEW_RECORD_SCHEMA>>;
type ReviewItemUiState = DeepReadonly<{
  attachmentResult: Readonly<EvidenceAttachment> | null;
  evidenceOpen: boolean;
  itemId: number | null;
  selectedQid: string;
}>;
const EMPTY_REVIEW_ITEM_UI_STATE: ReviewItemUiState = {
  attachmentResult: null,
  evidenceOpen: false,
  itemId: null,
  selectedQid: "",
};
type DecisionRequest = DeepReadonly<{
  choice: string | null;
  itemId: number;
  status: ReviewStatus;
  subjectKey: string;
}>;
type EvidenceRequest = DeepReadonly<{
  itemId: number;
  evidence: Readonly<{ excerpt: string; source_class: ReviewEvidenceSourceClass; url: string }>;
}>;

type ReviewQueueQueryState = DeepReadonly<{
  currentItem: ReviewItem | null;
  items: readonly ReviewItem[];
  qids: readonly string[];
  queue: UseInfiniteQueryResult<InfiniteData<ReviewItems>>;
  summary: UseQueryResult<ReviewSummary>;
}>;

const payloadString = (value: Readonly<ApiJsonValue> | undefined): string | null => {
  const parsed = z.string().safeParse(value);
  if (!parsed.success || parsed.data.trim().length === 0) {
    return null;
  }
  return parsed.data;
};

const readQidCandidates = (item: DeepReadonly<ReviewItem> | null): readonly string[] => {
  if (item === null || item.kind !== "qid_match") {
    return [];
  }
  const parsed = z.array(REVIEW_RECORD_SCHEMA).safeParse(item.payload.candidates);
  if (!parsed.success) {
    return [];
  }
  const qids = parsed.data
    .map((candidate: DeepReadonly<ReviewPayloadRecord>) => payloadString(candidate.qid))
    .filter((qid): qid is string => qid !== null);
  return [...new Set(qids)];
};

const decisionFeedback = (result: Readonly<ReviewDecision>, subjectKey: string): string => {
  let outcome = "The decision was recorded.";
  if (result.materialized === true) {
    outcome = "The accepted claim was materialized.";
  } else if (result.materialized === false) {
    outcome = "The decision was recorded; the claim was not materialized.";
  }
  let policy = "";
  if (result.policy_failure !== null && result.policy_failure !== undefined) {
    policy = ` Policy gate: ${result.policy_failure}`;
  }
  return `${subjectKey}: ${result.status}. ${outcome}${policy}`;
};

const useReviewQueueQueries = (kind: string, selectedIndex: number): ReviewQueueQueryState => {
  const summary = useQuery({ queryFn: fetchReviewSummary, queryKey: ["review-summary"], retry: 1 });
  const queue = useInfiniteQuery<
    ReviewItems,
    Error,
    InfiniteData<ReviewItems>,
    readonly unknown[],
    number
  >({
    getNextPageParam: (lastPage) => {
      if (!lastPage.has_more) {
        return null;
      }
      return lastPage.next_offset ?? undefined;
    },
    initialPageParam: 0,
    queryFn: ({ pageParam }) => fetchReviewItems(kind, { limit: PAGE_SIZE, offset: pageParam }),
    queryKey: ["review-items", kind],
    retry: 1,
  });
  const items = useMemo(() => queue.data?.pages.flatMap((page) => page.items) ?? [], [queue.data]);
  const currentItem = items[selectedIndex] ?? null;
  const qids = useMemo(() => readQidCandidates(currentItem), [currentItem]);
  return { currentItem, items, qids, queue, summary };
};

const useReviewQueueMutations = (props: DeepReadonly<{
  kind: string;
  queryClient: QueryClient;
  session: ReviewQueueSession;
}>) => {
  const { itemUiState, setDecisionMessage, setSelectedIndex } = props.session;
  const decision = useMutation({
    mutationFn: (request: DecisionRequest) => {
      if (request.choice === null) {
        return decideReviewItem(request.itemId, { status: request.status });
      }
      return decideReviewItem(request.itemId, { choice: request.choice, status: request.status });
    },
    onError: () => {
      setDecisionMessage(null);
    },
    onSuccess: async (result, request) => {
      setDecisionMessage(decisionFeedback(result, request.subjectKey));
      setSelectedIndex(0);
      itemUiState.setSelectedQid("");
      itemUiState.setEvidenceOpen(false);
      await Promise.all([
        props.queryClient.invalidateQueries({ queryKey: ["review-items", props.kind] }),
        props.queryClient.invalidateQueries({ queryKey: ["review-summary"] }),
      ]);
    },
  });
  const attachment = useMutation({
    mutationFn: (request: EvidenceRequest) => attachReviewEvidence(request.itemId, request.evidence),
    onSuccess: async (result) => {
      itemUiState.setAttachmentResult(result);
      await Promise.all([
        props.queryClient.invalidateQueries({ queryKey: ["review-items", props.kind] }),
        props.queryClient.invalidateQueries({ queryKey: ["review-summary"] }),
      ]);
    },
  });
  return { attachment, decision };
};

const useReviewQueueNavigation = (props: DeepReadonly<{
  items: readonly Readonly<ReviewItem>[];
  selectedIndex: number;
  hasNextPage: boolean;
  isFetchingNextPage: boolean;
  fetchNextPage: () => Promise<Readonly<{ isError: boolean; itemCount: number }>>;
  setSelectedIndex: (index: number | ((current: number) => number)) => void;
  setDecisionMessage: (message: string | null) => void;
}>) => {
  const {
    fetchNextPage,
    hasNextPage,
    isFetchingNextPage,
    items,
    selectedIndex,
    setDecisionMessage,
    setSelectedIndex,
  } = props;
  const loadNext = useCallback(async () => {
    setDecisionMessage(null);
    if (selectedIndex + 1 < items.length) {
      setSelectedIndex((index) => index + 1);
      return;
    }
    if (!hasNextPage || isFetchingNextPage) {
      return;
    }
    const result = await fetchNextPage();
    if (!result.isError && result.itemCount > items.length) {
      setSelectedIndex(items.length);
    }
  }, [
    fetchNextPage,
    hasNextPage,
    isFetchingNextPage,
    items.length,
    selectedIndex,
    setDecisionMessage,
    setSelectedIndex,
  ]);
  return { canLoadNext: selectedIndex + 1 < items.length || hasNextPage, loadNext };
};

type ReviewQueuePaginationProps = DeepReadonly<{
  items: ReviewQueueQueryState["items"];
  queue: ReviewQueueQueryState["queue"];
  selectedIndex: number;
  setDecisionMessage: (message: string | null) => void;
  setSelectedIndex: (index: number | ((current: number) => number)) => void;
}>;

const useReviewQueuePagination = (props: ReviewQueuePaginationProps) => {
  const fetchNextQueuePage = props.queue.fetchNextPage;
  const fetchNextPage = useCallback(async () => {
    const result = await fetchNextQueuePage();
    const itemCount = result.data?.pages.flatMap((page) => page.items).length ?? 0;
    return { isError: result.isError, itemCount };
  }, [fetchNextQueuePage]);
  return useReviewQueueNavigation({
    fetchNextPage,
    hasNextPage: props.queue.hasNextPage,
    isFetchingNextPage: props.queue.isFetchingNextPage,
    items: props.items,
    selectedIndex: props.selectedIndex,
    setDecisionMessage: props.setDecisionMessage,
    setSelectedIndex: props.setSelectedIndex,
  });
};

type ReviewQueueOperationsProps = DeepReadonly<{
  queryClient: QueryClient;
  session: ReviewQueueSession;
}>;

const useReviewQueueSubmissionActions = (props: ReviewQueueOperationsProps) => {
  const { queryClient, session } = props;
  const state = session.state;
  const mutations = useReviewQueueMutations({ kind: state.kind, queryClient, session });
  const itemActions = useReviewQueueItemActions({
    attachmentPending: mutations.attachment.isPending,
    currentItem: state.currentItem,
    decisionPending: mutations.decision.isPending,
    operatorConfigured: state.operatorConfigured,
    qids: state.qids,
    selectedQid: state.selectedQid,
    setDecisionMessage: session.setDecisionMessage,
    submitDecision: mutations.decision.mutate,
    submitEvidence: mutations.attachment.mutate,
  });
  return { itemActions, mutations };
};

const useReviewQueueOperations = (props: ReviewQueueOperationsProps) => {
  const { session } = props;
  const state = session.state;
  const { itemActions, mutations } = useReviewQueueSubmissionActions(props);
  const navigation = useReviewQueuePagination({
    items: state.items,
    queue: state.queue,
    selectedIndex: state.selectedIndex,
    setDecisionMessage: session.setDecisionMessage,
    setSelectedIndex: session.setSelectedIndex,
  });
  useReviewQueueKeyboard({
    currentItemKind: state.currentItem?.kind,
    loadNext: navigation.loadNext,
    recordDecision: itemActions.recordDecision,
    setEvidenceOpen: state.setEvidenceOpen,
  });
  return { ...mutations, ...navigation, ...itemActions };
};

type ReviewItemUiStateActions = DeepReadonly<{
  attachmentResult: Readonly<EvidenceAttachment> | null;
  evidenceOpen: boolean;
  reset: () => void;
  selectedQid: string;
  setAttachmentResult: (result: Readonly<EvidenceAttachment> | null) => void;
  setEvidenceOpen: (open: boolean) => void;
  setSelectedQid: (qid: string) => void;
}>;

type ReviewQueueSessionState = DeepReadonly<{
  attachmentResult: Readonly<EvidenceAttachment> | null;
  currentItem: ReviewItem | null;
  decisionMessage: string | null;
  evidenceOpen: boolean;
  items: ReviewQueueQueryState["items"];
  kind: string;
  operatorConfigured: boolean;
  qids: readonly string[];
  queue: ReviewQueueQueryState["queue"];
  selectedIndex: number;
  selectedQid: string;
  setEvidenceOpen: (open: boolean) => void;
  setKind: (kind: string) => void;
  setSelectedQid: (qid: string) => void;
  summary: ReviewQueueQueryState["summary"];
}>;

type ReviewQueueSession = DeepReadonly<{
  itemUiState: ReviewItemUiStateActions;
  setDecisionMessage: (message: string | null) => void;
  setSelectedIndex: (index: number | ((current: number) => number)) => void;
  state: ReviewQueueSessionState;
}>;

const getCurrentReviewItemUiState = (
  storedState: Readonly<ReviewItemUiState>,
  currentItemId: number | null,
): Readonly<ReviewItemUiState> => {
  if (currentItemId === null) {
    return EMPTY_REVIEW_ITEM_UI_STATE;
  }
  if (storedState.itemId === currentItemId) {
    return storedState;
  }
  return { ...EMPTY_REVIEW_ITEM_UI_STATE, itemId: currentItemId };
};

const useReviewItemUiStateActions = (
  currentItemId: number | null,
  setStoredState: Dispatch<SetStateAction<ReviewItemUiState>>,
): Pick<ReviewItemUiStateActions, "reset" | "setAttachmentResult" | "setEvidenceOpen" | "setSelectedQid"> => {
  const updateCurrentItemUiState = useCallback(
    (update: (state: Readonly<ReviewItemUiState>) => ReviewItemUiState) => {
      setStoredState((previous) => update(getCurrentReviewItemUiState(previous, currentItemId)));
    },
    [currentItemId, setStoredState],
  );
  const reset = useCallback(() => {
    setStoredState(EMPTY_REVIEW_ITEM_UI_STATE);
  }, [setStoredState]);
  const setSelectedQid = useCallback((qid: string) => {
    updateCurrentItemUiState((state) => ({ ...state, selectedQid: qid }));
  }, [updateCurrentItemUiState]);
  const setEvidenceOpen = useCallback((open: boolean) => {
    updateCurrentItemUiState((state) => ({ ...state, evidenceOpen: open }));
  }, [updateCurrentItemUiState]);
  const setAttachmentResult = useCallback((result: Readonly<EvidenceAttachment> | null) => {
    updateCurrentItemUiState((state) => ({ ...state, attachmentResult: result }));
  }, [updateCurrentItemUiState]);
  return { reset, setAttachmentResult, setEvidenceOpen, setSelectedQid };
};

const useReviewItemUiState = (currentItemId: number | null): ReviewItemUiStateActions => {
  const [storedState, setStoredState] = useState<ReviewItemUiState>(EMPTY_REVIEW_ITEM_UI_STATE);
  const currentState = getCurrentReviewItemUiState(storedState, currentItemId);
  const actions = useReviewItemUiStateActions(currentItemId, setStoredState);
  return {
    attachmentResult: currentState.attachmentResult,
    evidenceOpen: currentState.evidenceOpen,
    ...actions,
    selectedQid: currentState.selectedQid,
  };
};

type ReviewQueueItemActions = DeepReadonly<{
  attachEvidence: (evidence: EvidenceRequest["evidence"]) => void;
  recordDecision: (status: ReviewStatus) => void;
}>;

type ReviewQueueItemActionsProps = DeepReadonly<{
  attachmentPending: boolean;
  currentItem: Readonly<ReviewItem> | null;
  decisionPending: boolean;
  operatorConfigured: boolean;
  qids: readonly string[];
  selectedQid: string;
  setDecisionMessage: (message: string | null) => void;
  submitDecision: (request: DecisionRequest) => void;
  submitEvidence: (request: EvidenceRequest) => void;
}>;

const missingDecisionChoiceMessage = (
  currentItem: DeepReadonly<ReviewItem>,
  status: ReviewStatus,
  qids: readonly string[],
  selectedQid: string,
): string | null => {
  if (status !== "accepted" || currentItem.kind !== "qid_match") {
    return null;
  }
  if (qids.length === 0) {
    return "This QID match has no candidate choices; acceptance is unavailable.";
  }
  if (selectedQid.length === 0) {
    return "Choose one of the returned QID candidates before accepting.";
  }
  return null;
};

const createReviewDecisionRequest = (
  currentItem: DeepReadonly<ReviewItem>,
  status: ReviewStatus,
  selectedQid: string,
): DecisionRequest => {
  let choice: string | null = null;
  if (status === "accepted" && currentItem.kind === "qid_match") {
    choice = selectedQid;
  }
  return {
    choice,
    itemId: currentItem.id,
    status,
    subjectKey: currentItem.subject_key,
  };
};

const useReviewQueueItemActions = (props: ReviewQueueItemActionsProps): ReviewQueueItemActions => {
  const { attachmentPending, currentItem, decisionPending, operatorConfigured,
    qids, selectedQid, setDecisionMessage, submitDecision, submitEvidence } = props;
  const recordDecision = useCallback((status: ReviewStatus) => {
    if (currentItem === null || decisionPending || !operatorConfigured) {
      return;
    }
    const missingChoiceMessage = missingDecisionChoiceMessage(currentItem, status, qids, selectedQid);
    if (missingChoiceMessage !== null) {
      setDecisionMessage(missingChoiceMessage);
      return;
    }
    setDecisionMessage(null);
    submitDecision(createReviewDecisionRequest(currentItem, status, selectedQid));
  }, [
    currentItem,
    decisionPending,
    operatorConfigured,
    qids,
    selectedQid,
    setDecisionMessage,
    submitDecision,
  ]);
  const attachEvidence = useCallback((evidence: EvidenceRequest["evidence"]) => {
    if (currentItem === null || currentItem.kind !== "claim" || attachmentPending || !operatorConfigured) {
      return;
    }
    submitEvidence({ evidence, itemId: currentItem.id });
  }, [attachmentPending, currentItem, operatorConfigured, submitEvidence]);
  return { attachEvidence, recordDecision };
};

const useReviewQueueSession = (): ReviewQueueSession => {
  const [kind, setKind] = useState("alias_link");
  const [selectedIndex, setSelectedIndex] = useState(0);
  const [decisionMessage, setDecisionMessage] = useState<string | null>(null);
  const queryState = useReviewQueueQueries(kind, selectedIndex);
  const itemUiState = useReviewItemUiState(queryState.currentItem?.id ?? null);
  const { reset } = itemUiState;
  const operatorConfigured = queryState.summary.data?.operator_configured === true;
  const changeKind = useCallback((nextKind: string) => {
    setKind(nextKind);
    setSelectedIndex(0);
    reset();
    setDecisionMessage(null);
  }, [reset]);
  const state: ReviewQueueSessionState = {
    ...queryState,
    attachmentResult: itemUiState.attachmentResult,
    decisionMessage,
    evidenceOpen: itemUiState.evidenceOpen,
    kind,
    operatorConfigured,
    selectedIndex,
    selectedQid: itemUiState.selectedQid,
    setEvidenceOpen: itemUiState.setEvidenceOpen,
    setKind: changeKind,
    setSelectedQid: itemUiState.setSelectedQid,
  };
  return { itemUiState, setDecisionMessage, setSelectedIndex, state };
};

const useReviewQueueState = () => {
  const queryClient = useQueryClient();
  const session = useReviewQueueSession();
  const operations = useReviewQueueOperations({ queryClient, session });
  return { ...session.state, ...operations };
};

export { useReviewQueueState };
