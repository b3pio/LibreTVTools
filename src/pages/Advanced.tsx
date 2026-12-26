import { Pause, Play } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState, type FormEvent, type KeyboardEvent } from "react";
import { toast } from "sonner";
import { api, type LogLevel } from "../lib/api";
import { attempt, errorText, useApps } from "../lib/state";
import { Button, Input, PageFrame, SearchInput, Section, Select, cx } from "../ui";

interface Line {
  command: string;
  output: string;
  failed: boolean;
}

const LEVELS: { value: LogLevel; label: string }[] = [
  { value: "error", label: "Errors" },
  { value: "warning", label: "Warnings" },
  { value: "info", label: "Info" },
  { value: "all", label: "Everything" },
];
const ANY_APP = "any";

function lineColor(line: string) {
  const level = /^\S+ +\S+ +\d+ +\d+ ([VDIWEF]) /.exec(line)?.[1];
  return level === "E" || level === "F" ? "text-red" : level === "W" ? "text-yellow" : "text-muted";
}

function Log({ serial }: { serial: string }) {
  const [level, setLevel] = useState<LogLevel>("error");
  const [pkg, setPkg] = useState(ANY_APP);
  const [search, setSearch] = useState("");
  const [live, setLive] = useState(false);
  const apps = useApps(serial).data?.filter((a) => a.installed && a.enabled && (!a.system || a.tv)) ?? [];
  const only = pkg === ANY_APP ? null : pkg;
  const log = useQuery({ queryKey: ["log", serial, level, pkg], queryFn: () => api.log(serial, level, only), enabled: live, refetchInterval: live ? 2500 : false, staleTime: Infinity });
  const box = useRef<HTMLDivElement>(null);
  const word = search.trim().toLowerCase();
  const lines = (log.data ?? "").split("\n").filter((l) => l && !l.startsWith("--------- ") && l.toLowerCase().includes(word));

  const stuck = useRef(true);
  useEffect(() => {
    if (box.current && stuck.current) box.current.scrollTop = box.current.scrollHeight;
  }, [log.data, word]);

  const save = async () => {
    const path = await attempt(api.saveLog(serial, level, only));
    if (path) toast.success("Log saved", { action: { label: "Show", onClick: () => void attempt(api.showInFolder(path)) } });
  };

  return (
    <Section
      title="The TV's log"
      aside={
        <span className="flex gap-2">
          <Button onClick={() => void save()}>Save to file</Button>
          <Button icon={live ? Pause : Play} onClick={() => setLive(!live)}>
            {live ? "Pause" : "Start"}
          </Button>
        </span>
      }
    >
      <div className="rounded-lg bg-panel p-4">
        <div className="flex gap-2">
          <Select label="How much to show" className="w-32" value={level} options={LEVELS} onChange={(v) => setLevel(v as LogLevel)} />
          <Select label="App" className="w-48" value={pkg} options={[{ value: ANY_APP, label: "Every app" }, ...apps.map((a) => ({ value: a.package, label: a.label }))]} onChange={setPkg} />
          <SearchInput aria-label="Search the log" placeholder="Only lines with" value={search} onChange={(e) => setSearch(e.target.value)} className="min-w-0 flex-1" />
        </div>
        {log.isError ? (
          <p className="mt-3 text-muted">{errorText(log.error)}</p>
        ) : log.data === undefined ? (
          <p className="mt-3 max-w-[68ch] leading-5 text-muted">Shows what apps and the system write while they run. Press Start, then do the thing that goes wrong. A saved log can contain private details, so look through it before you share it.</p>
        ) : (
          <div
            ref={box}
            onScroll={(e) => (stuck.current = e.currentTarget.scrollHeight - e.currentTarget.scrollTop - e.currentTarget.clientHeight < 30)}
            className="selectable mt-3 h-[38vh] overflow-y-auto rounded-md bg-canvas p-3 font-mono text-[12px] leading-[18px]"
          >
            {lines.length === 0 && <span className="text-muted">No lines yet.</span>}
            {lines.map((l, i) => (
              <div key={i} className={cx("whitespace-pre-wrap break-all", lineColor(l))}>
                {l}
              </div>
            ))}
          </div>
        )}
      </div>
    </Section>
  );
}

export function AdvancedPage({ serial }: { serial: string }) {
  const [lines, setLines] = useState<Line[]>([]);
  const [command, setCommand] = useState("");
  const [busy, setBusy] = useState(false);
  const back = useRef(0);
  const end = useRef<HTMLDivElement>(null);

  const run = async (e: FormEvent) => {
    e.preventDefault();
    const text = command.trim();
    if (!text || busy) return;
    setBusy(true);
    let line: Line;
    try {
      const { code, output } = await api.command(serial, text);
      line = { command: text, output: output.trimEnd() || (code === 0 ? "Done, with no output." : `Exit code ${code}`), failed: code !== 0 };
    } catch (error) {
      line = { command: text, output: errorText(error), failed: true };
    }
    setLines((l) => [...l.slice(-49), line]);
    setCommand("");
    back.current = 0;
    setBusy(false);
    setTimeout(() => end.current?.scrollIntoView({ block: "nearest" }));
  };

  const recall = (e: KeyboardEvent) => {
    if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
    e.preventDefault();
    back.current = Math.min(lines.length, Math.max(0, back.current + (e.key === "ArrowUp" ? 1 : -1)));
    setCommand(back.current ? lines[lines.length - back.current].command : "");
  };

  return (
    <PageFrame title="Advanced">
      <Section title="Run a command" aside={<Button onClick={() => void attempt(api.terminal(serial))}>Open a terminal</Button>}>
        <div className="rounded-lg bg-panel p-4">
          {lines.length > 0 && (
            <div className="mb-3 max-h-[46vh] overflow-y-auto rounded-md bg-canvas p-3 font-mono text-[13px] leading-5">
              {lines.map((l, i) => (
                <div key={i} className="mb-3 last:mb-0">
                  <div className="selectable break-all font-semibold">{l.command}</div>
                  <pre className={cx("whitespace-pre-wrap break-all", l.failed ? "text-red" : "text-muted")}>{l.output}</pre>
                </div>
              ))}
              <div ref={end} />
            </div>
          )}
          <form onSubmit={run} className="flex gap-2">
            <Input aria-label="Command" placeholder="dumpsys battery" value={command} onChange={(e) => setCommand(e.target.value)} onKeyDown={recall} className="flex-1 font-mono" />
            <Button type="submit" kind="primary" busy={busy} disabled={!command.trim()}>
              Run
            </Button>
          </form>
          <p className="mt-2 text-[13px] text-muted">It runs on the TV as it is, so only use commands you understand. Start it with adb to run ADB itself, for example adb push or adb logcat -d. It stops after 60 seconds; use a terminal for longer ones.</p>
        </div>
      </Section>
      <Log serial={serial} />
    </PageFrame>
  );
}
