import { CheckCircle, CircleNotch, HandPointing, MinusCircle, XCircle } from "@phosphor-icons/react";
import { useState } from "react";
import { api, type Job } from "./lib/api";
import { attempt, useStore } from "./lib/state";
import { Button, Modal, cx } from "./ui";

const ICONS = {
  running: { icon: CircleNotch, color: "text-blue animate-spin" },
  waiting: { icon: HandPointing, color: "text-yellow" },
  done: { icon: CheckCircle, color: "text-green" },
  failed: { icon: XCircle, color: "text-red" },
  cancelled: { icon: MinusCircle, color: "text-muted" },
};

const active = (job: Job) => job.state === "running" || job.state === "waiting";

function JobRow({ job, onLog }: { job: Job; onLog: () => void }) {
  const { icon: I, color } = ICONS[job.state];
  return (
    <div className="relative flex items-center gap-3 px-7 py-2.5">
      <I size={20} weight={active(job) ? "bold" : "fill"} className={cx("shrink-0", color)} />
      <div className="min-w-0 flex-1" role="status">
        <div className="truncate font-medium">{job.title}</div>
        {job.message && (
          <div title={job.message} className={cx("selectable line-clamp-2 text-[13px] leading-[18px]", job.state === "waiting" ? "text-yellow" : "text-muted")}>
            {job.message}
          </div>
        )}
      </div>
      {job.progress !== null && <span className="tabular-nums text-muted">{Math.round(job.progress * 100)}%</span>}
      {job.path && <Button onClick={() => void attempt(api.showInFolder(job.path!))}>Show</Button>}
      <Button kind="quiet" onClick={onLog}>
        Log
      </Button>
      {active(job) && <Button onClick={() => void api.cancelJob(job.id)}>{job.stopLabel}</Button>}
      {active(job) && job.progress !== null && (
        <div className="absolute inset-x-0 bottom-0 h-0.5 bg-line">
          <div className="h-full bg-blue transition-[width]" style={{ width: `${job.progress * 100}%` }} />
        </div>
      )}
    </div>
  );
}

export function JobStrip() {
  const jobs = useStore((s) => s.jobs);
  const [open, setOpen] = useState(false);
  const [logId, setLogId] = useState<number | null>(null);
  if (jobs.length === 0) return null;

  const newest = [...jobs].sort((a, b) => Number(active(b)) - Number(active(a)) || b.id - a.id);
  const shown = open ? newest : newest.slice(0, 1);
  const log = jobs.find((j) => j.id === logId);

  const clear = async () => {
    await api.clearJobs();
    useStore.setState({ jobs: jobs.filter(active) });
    setOpen(false);
  };

  return (
    <section aria-label="Activity" className="border-t border-line bg-panel">
      <div className="max-h-72 divide-y divide-line overflow-y-auto">
        {shown.map((job) => (
          <JobRow key={job.id} job={job} onLog={() => setLogId(job.id)} />
        ))}
      </div>
      {(jobs.length > 1 || !jobs.some(active)) && (
        <div className="flex justify-end gap-1 px-7 pb-2">
          {jobs.length > 1 && (
            <Button kind="quiet" onClick={() => setOpen(!open)}>
              {open ? "Show only the latest" : `Show all ${jobs.length}`}
            </Button>
          )}
          {!jobs.every(active) && (
            <Button kind="quiet" onClick={() => void clear()}>
              Clear finished
            </Button>
          )}
        </div>
      )}
      {log && (
        <Modal title={log.title} wide onClose={() => setLogId(null)}>
          <pre className="m-5 min-h-24 overflow-auto whitespace-pre-wrap break-all rounded-lg bg-canvas p-4 font-mono text-[13px] leading-5">
            {log.log.join("\n") || "Nothing yet."}
          </pre>
        </Modal>
      )}
    </section>
  );
}
