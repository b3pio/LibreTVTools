import { Warning } from "@phosphor-icons/react";
import { useMemo, useState } from "react";
import { api, type AppInfo } from "../lib/api";
import { plural } from "../lib/format";
import { ask, attempt, refreshTv, useApps, useIcons } from "../lib/state";
import { Button, Checkbox, Empty, Failed, Loading, PageFrame, SearchInput, Segments, WebLink, cx } from "../ui";
import { AppDialog, AppIcon } from "./Apps";

const UAD = "https://github.com/Universal-Debloater-Alliance/universal-android-debloater-next-generation";

type Group = "safe" | "optional" | "keep" | "unknown" | "off";

const GROUPS: { value: Group; label: string; about: string; empty: string }[] = [
  { value: "safe", label: "Safe", about: "Most people never notice that these are gone: ads, tracking, shop demos, tests and leftovers from the setup.", empty: "Nothing here is left to turn off." },
  { value: "optional", label: "Your choice", about: "The TV works without these, but each does something you may use. Read what you lose first.", empty: "Nothing here is left to turn off." },
  { value: "keep", label: "Leave on", about: "The TV, its remote or other apps need these, so they cannot be selected.", empty: "No app on this TV is known to be needed." },
  { value: "unknown", label: "Unknown", about: "Nothing is known about these. Some belong to the TV's own system, so leave them on unless you know them.", empty: "Every built-in app on this TV is known." },
  { value: "off", label: "Off", about: "Turned off or removed. Turn an app on again when something you use stopped working. The maker may have turned some off too, and those can stay off.", empty: "Apps you turn off or remove are listed here, so you can bring them back." },
];

const isOff = (app: AppInfo) => !app.installed || !app.enabled;
const belongs = (app: AppInfo, group: Group) => app.advice !== null && (group === "off" ? isOff(app) : !isOff(app) && app.advice.verdict === group);

function AppRow({ app, icon, picked, onPick, onOpen }: { app: AppInfo; icon?: string; picked: boolean; onPick?: (on: boolean) => void; onOpen: () => void }) {
  const { about, without, uad } = app.advice!;
  return (
    <li className={cx("row-tall flex gap-3 px-4 hover:bg-raised/50", picked && "bg-raised/60")}>
      {onPick && (
        <span className="pt-5">
          <Checkbox label={`Select ${app.label}`} checked={picked} onChange={onPick} />
        </span>
      )}
      <button type="button" onClick={onOpen} className="flex min-w-0 flex-1 items-start gap-3 py-3 text-left">
        <AppIcon data={icon} />
        <span className="min-w-0 flex-1 leading-5">
          <span className="flex items-baseline gap-2">
            <span className="max-w-full shrink-0 truncate font-medium">{app.label}</span>
            {app.label !== app.package && <span className="truncate text-[13px] text-muted">{app.package}</span>}
          </span>
          {about && <span className="line-clamp-3 max-w-[80ch] whitespace-pre-line text-muted">{about}</span>}
          {without && (
            <span className="flex max-w-[80ch] gap-1.5">
              <Warning size={15} className="mt-[3px] shrink-0 text-yellow" />
              {without}
            </span>
          )}
        </span>
        <span className="shrink-0 text-[13px] leading-5 text-muted">
          {isOff(app) ? (app.installed ? "Turned off" : "Removed") : uad && "UAD"}
        </span>
      </button>
    </li>
  );
}

export function DebloatPage({ serial }: { serial: string }) {
  const apps = useApps(serial);
  const icons = useIcons(serial).data;
  const [group, setGroup] = useState<Group>("safe");
  const [search, setSearch] = useState("");
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [openPackage, setOpenPackage] = useState<string | null>(null);

  const found = useMemo(() => {
    const words = search.toLowerCase().split(/\s+/).filter(Boolean);
    return apps.data?.filter((a) => words.every((w) => `${a.label} ${a.package} ${a.advice?.about}`.toLowerCase().includes(w))) ?? [];
  }, [apps.data, search]);
  const { about, empty } = GROUPS.find((g) => g.value === group)!;
  const rows = found.filter((a) => belongs(a, group));
  const selectable = group !== "keep" && group !== "unknown";
  const chosen = selectable ? rows.filter((a) => picked.has(a.package)) : [];
  const opened = apps.data?.find((a) => a.package === openPackage);

  const pick = (pkg: string, on: boolean) => {
    const next = new Set(picked);
    if (on) next.add(pkg);
    else next.delete(pkg);
    setPicked(next);
  };

  const change = async (kind: "turnOff" | "remove" | "restore") => {
    const names = chosen.length === 1 ? chosen[0].label : plural(chosen.length, "app");
    const question = {
      turnOff: { title: `Turn off ${names}?`, body: "They stay on the TV but cannot run any more. You can turn them on again here, under Off.", confirm: "Turn off" },
      remove: {
        title: `Remove ${names}?`,
        body: "Turning apps off does the same and keeps their data. Built-in apps can be put back here, under Off, but without their data. Apps from a store have to be installed again.",
        confirm: "Remove",
        danger: true,
      },
      restore: null,
    }[kind];
    if (question && !(await ask(question))) return;
    await attempt(api.changeApps(serial, chosen.map((a) => a.package), kind));
    setPicked(new Set());
  };

  return (
    <PageFrame
      title="Debloat"
      about="What each preinstalled app on this TV is for, and whether the TV can do without it."
      bar={
        <>
          <Segments
            label="Which apps"
            value={group}
            onChange={(g) => {
              setGroup(g);
              setPicked(new Set());
            }}
            options={GROUPS.map((g) => ({ value: g.value, label: g.label, count: apps.data ? found.filter((a) => belongs(a, g.value)).length : undefined }))}
          />
          <SearchInput aria-label="Search apps" placeholder="Name, package or purpose" value={search} onChange={(e) => setSearch(e.target.value)} className="min-w-0 flex-1" />
        </>
      }
    >
      <p className="mb-3 max-w-[80ch] leading-5 text-muted">{about}</p>
      {apps.isPending ? (
        <Loading what="Scanning the apps on the TV" />
      ) : apps.isError ? (
        <Failed error={apps.error} retry={() => void apps.refetch()} />
      ) : rows.length === 0 ? (
        <Empty title={search ? "No app matches" : "Nothing here"}>{search ? "Try part of the name, or look under the other tabs." : empty}</Empty>
      ) : (
        <div className="overflow-clip rounded-lg bg-panel">
          {selectable && (
            <div className="sticky -top-1 z-10 flex h-12 items-center gap-3 border-b border-line bg-panel px-4">
              <Checkbox label="Select all" checked={chosen.length === rows.length} onChange={(on) => setPicked(new Set(on ? rows.map((a) => a.package) : []))} />
              {chosen.length === 0 ? (
                <span className="text-muted">Select all</span>
              ) : (
                <>
                  <span className="flex-1 font-medium">{plural(chosen.length, "app")} selected</span>
                  {group === "off" ? (
                    <Button kind="primary" onClick={() => void change("restore")}>
                      Turn on
                    </Button>
                  ) : (
                    <>
                      <Button onClick={() => void attempt(api.backUp(serial, chosen.map((a) => a.package)))}>Back up</Button>
                      <Button kind="danger" onClick={() => void change("remove")}>
                        Remove
                      </Button>
                      <Button kind="primary" onClick={() => void change("turnOff")}>
                        Turn off
                      </Button>
                    </>
                  )}
                </>
              )}
            </div>
          )}
          <ul className="divide-y divide-line">
            {rows.map((app) => (
              <AppRow
                key={app.package}
                app={app}
                icon={icons?.[app.package]}
                picked={picked.has(app.package)}
                onPick={selectable ? (on) => pick(app.package, on) : undefined}
                onOpen={() => setOpenPackage(app.package)}
              />
            ))}
          </ul>
        </div>
      )}
      {!apps.isPending && !apps.isError && (
        <div className="mt-3 flex items-start gap-6 text-[13px] leading-5 text-muted">
          <p className="max-w-[80ch]">
            {rows.some((a) => a.advice?.uad) && (
              <>
                Texts marked UAD come from <WebLink href={UAD}>Universal Android Debloater</WebLink>, whose list was made for phones.
              </>
            )}
          </p>
          <Button kind="quiet" className="ml-auto" onClick={() => void refreshTv()}>
            Scan again
          </Button>
        </div>
      )}
      {opened && <AppDialog serial={serial} app={opened} icon={icons?.[opened.package]} onClose={() => setOpenPackage(null)} />}
    </PageFrame>
  );
}
