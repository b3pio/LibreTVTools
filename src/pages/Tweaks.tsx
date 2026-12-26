import { useQuery } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { api, type Tweak } from "../lib/api";
import { attempt, queryClient, useApps, useIcons, useStore } from "../lib/state";
import { Button, Failed, Input, Loading, PageFrame, Row, Rows, Section, Select, Switch, type Option } from "../ui";
import { EntryRow } from "./GetApps";

const DEFAULT = "__default";
const CUSTOM = "__custom";

function customLabel(tweak: Tweak, value: string) {
  const scale = tweak.custom?.scale;
  return scale && Number(value) > 0 ? `${Math.round(Number(value) / scale)} minutes` : value;
}

function SpeedUpActions({ serial }: { serial: string }) {
  const run = (task: Parameters<typeof api.upkeep>[1]) => void attempt(api.upkeep(serial, task));
  return (
    <>
      <Row title="Stop background apps" help="Closes the apps you installed, but not the home screen, keyboard or VPN.">
        <Button onClick={() => run("stopApps")}>Stop apps</Button>
      </Row>
      <Row title="Clear app caches" help="Frees storage. Apps load some pictures again the next time.">
        <Button onClick={() => run("caches")}>Clear caches</Button>
      </Row>
      <Row title="Trim storage" help="Tells the storage which space is free, which keeps a full or old box from slowing down. Android also does this by itself when the TV is idle.">
        <Button onClick={() => run("storage")}>Trim</Button>
      </Row>
      <Row title="Recompile apps" help="Prepares the parts of each app you use most, which Android normally does at night. Can help after a system update. Takes 10 minutes or more.">
        <Button onClick={() => run("compile")}>Recompile</Button>
      </Row>
    </>
  );
}

function TweakRow({ serial, tweak, showCommand, names }: { serial: string; tweak: Tweak; showCommand: boolean; names: Map<string, string> }) {
  const [custom, setCustom] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  // A screensaver is stored as package/class; the app's name says more.
  const options: Option[] = tweak.choices.map((c) => ({ value: c.value, label: names.get(c.label.split("/")[0]) ?? c.label }));
  const repeated = options.filter((o, i) => options.findIndex((x) => x.label === o.label) !== i).map((o) => o.label);
  for (const o of options) if (repeated.includes(o.label)) o.label += ` (${o.value.split(".").pop()})`;
  if (tweak.value !== null && !options.some((o) => o.value === tweak.value)) options.push({ value: tweak.value, label: customLabel(tweak, tweak.value) });
  if (tweak.resettable || tweak.value === null) options.unshift({ value: DEFAULT, label: "TV's default" });
  if (tweak.custom) options.push({ value: CUSTOM, label: "Other…" });

  const set = async (value: string | null) => {
    setBusy(true);
    const seconds = await attempt(api.setTweak(serial, tweak.id, value), undefined);
    if (seconds) useStore.setState({ trial: { title: tweak.title, ends: Date.now() + seconds * 1000 } });
    await queryClient.invalidateQueries({ queryKey: ["tv", serial] });
    setBusy(false);
  };
  const choose = (value: string) => {
    if (value === CUSTOM) setCustom("");
    else if (value !== DEFAULT || tweak.resettable) void set(value === DEFAULT ? null : value);
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    const typed = custom!.trim();
    const scale = tweak.custom?.scale;
    void set(scale ? String(Math.round(Number(typed) * scale)) : typed).then(() => setCustom(null));
  };
  const valid = !!custom?.trim() && (!tweak.custom?.scale || Number(custom) > 0);

  return (
    <Row
      title={tweak.title}
      help={tweak.help}
      below={showCommand && <pre className="mt-2 whitespace-pre-wrap rounded-md bg-canvas px-3 py-2 font-mono text-[13px] leading-5 text-muted">{tweak.command}</pre>}
    >
      {custom === null ? (
        <fieldset disabled={busy} className={busy ? "opacity-50" : ""}>
          <Select label={tweak.title} value={tweak.value ?? DEFAULT} options={options} onChange={choose} className="w-56" />
        </fieldset>
      ) : (
        <form onSubmit={submit} className="flex gap-2">
          <Input autoFocus aria-label={tweak.title} placeholder={tweak.custom!.placeholder} value={custom} onChange={(e) => setCustom(e.target.value)} className="w-44" />
          <Button type="submit" kind="primary" busy={busy} disabled={!valid}>
            Set
          </Button>
          <Button onClick={() => setCustom(null)}>Cancel</Button>
        </form>
      )}
    </Row>
  );
}

export function TweaksPage({ serial }: { serial: string }) {
  const tweaks = useQuery({ queryKey: ["tv", serial, "tweaks"], queryFn: () => api.tweaks(serial) });
  const catalog = useQuery({ queryKey: ["catalog"], queryFn: api.catalog, staleTime: Infinity }).data;
  const apps = useApps(serial).data;
  const icons = useIcons(serial).data;
  const [showCommand, setShowCommand] = useState(false);
  if (tweaks.isPending) return <Loading what="Reading the TV's settings" />;
  if (tweaks.isError) return <Failed error={tweaks.error} retry={() => void tweaks.refetch()} />;
  const names = new Map(apps?.map((a) => [a.package, a.label]));
  const sound = catalog?.filter((e) => e.category === "Sound") ?? [];

  return (
    <PageFrame
      title="Tweaks"
      about="Settings the TV hides or makes hard to reach. Each shows what the TV uses now."
      actions={
        <label className="flex items-center gap-2.5 text-muted">
          Show commands
          <Switch label="Show commands" checked={showCommand} onChange={setShowCommand} />
        </label>
      }
    >
      {[...new Set(tweaks.data.map((t) => t.group))].map((group) => (
        <Section
          key={group}
          title={group}
          aside={
            group.startsWith("Screensaver") && (
              <Button kind="quiet" onClick={() => void attempt(api.startScreensaver(serial))}>
                Start the screensaver now
              </Button>
            )
          }
        >
          <Rows>
            {tweaks.data
              .filter((t) => t.group === group)
              .map((t) => (
                <TweakRow key={t.id} serial={serial} tweak={t} showCommand={showCommand} names={names} />
              ))}
            {group === "Speed up" && <SpeedUpActions serial={serial} />}
          </Rows>
          {group === "Speed up" && (
            <p className="mt-2 max-w-[68ch] text-[13px] leading-5 text-muted">
              Older tools also set screen_min_off_timeout, tap_duration_threshold, touch_blocking_period and sem_enhanced_cpu_responsiveness. Android TV does not read those settings, so they are left out. To clear one app&apos;s data, use Apps.
            </p>
          )}
        </Section>
      ))}
      {sound.length > 0 && (
        <Section title="Sound">
          <Rows>
            {sound.map((e) => (
              <EntryRow key={e.id} serial={serial} entry={e} app={apps?.find((a) => a.package === e.package)} icon={icons?.[e.package]} />
            ))}
          </Rows>
        </Section>
      )}
    </PageFrame>
  );
}
