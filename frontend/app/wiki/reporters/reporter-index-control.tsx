"use client";

import { useCallback, useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Loader2, RefreshCw } from "lucide-react";
import { triggerWikiReporterIndex } from "@/lib/api";
import type { WikiIndexJobStatus } from "@/lib/api";
import { WikiIndexJobStatusNotice } from "@/components/wiki-index-job-status";
import type { WikiIndexQueuedJob } from "@/components/wiki-index-job-status";

const ReporterIndexHeaderCopy = () => (
  <div>
    <h2 className="font-serif text-base">Reporter index</h2>
    <p className="mt-1 text-xs text-muted-foreground">
      Queue the all-mode reporter index; admission does not mean indexing has finished.
    </p>
  </div>
);

const ReporterIndexHeader = (
  props: Readonly<{ indexing: boolean; isPending: boolean; onQueue: () => void }>,
) => (
  <div className="flex flex-wrap items-center justify-between gap-3">
    <ReporterIndexHeaderCopy />
    <ReporterIndexButton
      indexing={props.indexing}
      isPending={props.isPending}
      onQueue={props.onQueue}
    />
  </div>
);

const ReporterIndexButtonIcon = (props: Readonly<{ indexing: boolean }>) => {
  if (props.indexing) {
    return <Loader2 aria-hidden="true" className="h-4 w-4 animate-spin" />;
  }
  return <RefreshCw aria-hidden="true" className="h-4 w-4" />;
};

const getIndexButtonLabel = (isPending: boolean, indexing: boolean): string => {
  if (isPending) {
    return "Queueing…";
  }
  if (indexing) {
    return "Index job active";
  }
  return "Queue reporter index";
};

const ReporterIndexButton = (
  props: Readonly<{
    indexing: boolean;
    isPending: boolean;
    onQueue: () => void;
  }>,
) => (
  <button
    className="inline-flex h-10 items-center gap-2 rounded-md border border-white/15 px-3 text-sm hover:bg-white/5 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary disabled:opacity-50"
    disabled={props.indexing}
    onClick={props.onQueue}
    type="button"
  >
    <ReporterIndexButtonIcon indexing={props.indexing} />
    {getIndexButtonLabel(props.isPending, props.indexing)}
  </button>
);

const ReporterIndexError = (props: Readonly<{ error: Readonly<Error> }>) => (
  <p className="mt-3 rounded-md border border-status-error/20 bg-status-error/30 p-3 text-sm text-status-error" role="alert">
    Could not queue reporter indexing: {props.error.message}
  </p>
);


const ReporterIndexControl = () => {
  const queryClient = useQueryClient();
  const [queuedJob, setQueuedJob] = useState<WikiIndexQueuedJob | null>(null);
  const [jobStatus, setJobStatus] = useState<WikiIndexJobStatus | null>(null);
  const { mutate: queueIndex, isPending, error } = useMutation({
    mutationFn: () => triggerWikiReporterIndex({ limit: 500, mode: "all" }),
    onSuccess: (job) => {
      setQueuedJob(job);
      setJobStatus(null);
      void queryClient.invalidateQueries({ queryKey: ["wiki-index-status"] });
    },
  });
  const handleFinished = useCallback(() => {
    void queryClient.invalidateQueries({ queryKey: ["bylines"] });
  }, [queryClient]);
  const handleQueue = useCallback(() => {
    setQueuedJob(null);
    setJobStatus(null);
    queueIndex();
  }, [queueIndex]);
  const indexing = isPending || jobStatus?.status === "queued" || jobStatus?.status === "running";

  return (
    <section aria-label="Reporter index control" className="max-w-xl rounded-xl border border-white/10 bg-black/20 p-4">
      <ReporterIndexHeader indexing={indexing} isPending={isPending} onQueue={handleQueue} />
      {error instanceof Error && <ReporterIndexError error={error} />}
      <WikiIndexJobStatusNotice
        onFinished={handleFinished}
        onJobUpdate={setJobStatus}
        queued={queuedJob}
      />
    </section>
  );
};

export { ReporterIndexControl };
