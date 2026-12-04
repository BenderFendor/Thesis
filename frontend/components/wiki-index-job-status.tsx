"use client";

import { useEffect, useRef } from "react";
import { useQuery } from "@tanstack/react-query";
import { fetchWikiIndexStatus } from "@/lib/api";
import type { WikiIndexJobStatus, WikiIndexStatus } from "@/lib/api";

interface WikiIndexQueuedJob {
  readonly job_id: number;
  readonly message: string;
  readonly status: "queued";
}

type WikiIndexJob = WikiIndexStatus["jobs"][number];

const formatJobCounts = (counts: WikiIndexJobStatus["counts"]): string =>
  Object.entries(counts)
    .map(([key, value]) => `${key.replaceAll("_", " ")}: ${JSON.stringify(value)}`)
    .join(" · ");

const getJobForId = (
  jobs: readonly WikiIndexJob[] | undefined,
  jobId: number | null,
): WikiIndexJob | undefined => {
  if (jobId === null) {
    return undefined;
  }
  return jobs?.find((job) => job.job_id === jobId);
};

const shouldPollJob = (job: WikiIndexJob | undefined): boolean =>
  job === undefined || job.status === "queued" || job.status === "running";

const getJobStatusRefetchInterval = (
  jobId: number | null,
  jobs: readonly WikiIndexJob[] | undefined,
): number | false => {
  if (jobId === null) {
    return false;
  }
  const job = getJobForId(jobs, jobId);
  if (shouldPollJob(job)) {
    return 2000;
  }
  return false;
};


const JobDetails = (props: Readonly<{ job: WikiIndexJob }>) => (
  <div className="mt-2 space-y-1 text-muted-foreground">
    <p>Job status: {props.job.status}</p>
    {props.job.detail !== null && <p>{props.job.detail}</p>}
    {Object.keys(props.job.counts).length > 0 && (
      <p>Counts: {formatJobCounts(props.job.counts)}</p>
    )}
    {props.job.retryable && <p>This job is marked retryable by the job ledger.</p>}
  </div>
);

const JobStatusResult = (
  props: Readonly<{ error: Error | null; job: WikiIndexJob | undefined }>,
) => {
  if (props.job !== undefined) {
    return <JobDetails job={props.job} />;
  }
  if (props.error instanceof Error) {
    return <p className="mt-2 text-status-warn">Current status is unavailable: {props.error.message}</p>;
  }
  return <output className="mt-2 text-muted-foreground">Waiting for job status from the index ledger…</output>;
};

const QueuedJobNotice = (props: Readonly<{
  error: Error | null;
  job: WikiIndexJob | undefined;
  queued: WikiIndexQueuedJob;
}>) => (
  <section aria-live="polite" className="mt-3 rounded-lg border border-sky-200/15 bg-sky-950/15 p-3 text-xs">
    <p className="font-medium text-sky-100">Index request queued · job #{props.queued.job_id}</p>
    <p className="mt-1 text-sky-100/75">{props.queued.message}</p>
    <JobStatusResult error={props.error} job={props.job} />
  </section>
);
const useJobStatusNotifications = (
  job: WikiIndexJob | undefined,
  onFinished: ((job: WikiIndexJobStatus) => void) | undefined,
  onJobUpdate: ((job: WikiIndexJobStatus) => void) | undefined,
) => {
  const notifiedJobStatus = useRef<string | null>(null);
  useEffect(() => {
    if (job === undefined) {
      return;
    }
    const statusKey = `${job.job_id}:${job.status}`;
    if (notifiedJobStatus.current === statusKey) {
      return;
    }
    notifiedJobStatus.current = statusKey;
    onJobUpdate?.(job);
    if (!shouldPollJob(job)) {
      onFinished?.(job);
    }
  }, [job, onFinished, onJobUpdate]);
};


const WikiIndexJobStatusNotice = ({
  queued,
  onFinished,
  onJobUpdate,
}: Readonly<{
  queued: WikiIndexQueuedJob | null;
  onFinished?: (job: WikiIndexJobStatus) => void;
  onJobUpdate?: (job: WikiIndexJobStatus) => void;
}>) => {
  const jobId = queued?.job_id ?? null;
  const status = useQuery({
    enabled: jobId !== null,
    queryFn: () => fetchWikiIndexStatus(jobId ?? undefined),
    queryKey: ["wiki-index-status", jobId],
    refetchInterval: (query) => getJobStatusRefetchInterval(jobId, query.state.data?.jobs),
    retry: 1,
  });
  const job = getJobForId(status.data?.jobs, jobId);
  useJobStatusNotifications(job, onFinished, onJobUpdate);

  if (queued === null) {
    return null;
  }
  return <QueuedJobNotice error={status.error} job={job} queued={queued} />;
};

export { WikiIndexJobStatusNotice };
export type { WikiIndexQueuedJob };
