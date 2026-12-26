import { ArrowCounterClockwise, Eraser, Play, Plus, Snowflake, StopCircle, Trash, type Icon } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { open } from "@tauri-apps/plugin-dialog";
import { useMemo, useState } from "react";
import { toast } from "sonner";
import { api, type Advice, type AppAction, type AppInfo } from "../lib/api";
import { bytes, date, plural } from "../lib/format";
import { ask, attempt, errorText, queryClient, refreshTv, useApps, useIcons, useStore } from "../lib/state";
import { Button, Checkbox, Empty, Failed, Loading, Menu, Modal, Notice, PageFrame, SearchInput, Segments, Switch, cx } from "../ui";

type Filter = "yours" | "system" | "disabled" | "removed";

const FILTERS: { value: Filter; label: string; test: (app: AppInfo) => boolean }[] = [
  { value: "yours", label: "Installed", test: (a) => a.installed && a.enabled && !a.system },
  { value: "system", label: "Built in", test: (a) => a.installed && a.enabled && a.system },
  { value: "disabled", label: "Off", test: (a) => a.installed && !a.enabled },
  { value: "removed", label: "Removed", test: (a) => !a.installed },
];

const STORES: Record<string, string> = {
  "com.android.vending": "Play Store",
  "com.amazon.venezia": "Amazon Appstore",
  "com.aurora.store": "Aurora Store",
  "org.fdroid.fdroid": "F-Droid",
  "dev.imranr.obtainium": "Obtainium",
};

interface Action {
  id: AppAction;
  label: string;
  icon: Icon;
  danger?: boolean;
  done: string;
  warn?: (names: string, apps: AppInfo[]) => { title: string; body: string };
}

/** What is known about built-in apps, for the question before they are changed. */
function known(apps: AppInfo[]) {
  const needed = apps.filter((a) => a.advice?.verdict === "keep").map((a) => a.label);
  if (apps.length > 1) return needed.length ? `The TV may need ${needed.join(", ")}. ` : "";
  const { about, without } = apps[0].advice ?? { about: "", without: "" };
  return [needed.length && "The TV may need this app.", about.split("\n")[0], without].filter(Boolean).map((text) => `${text} `).join("");
}

const ACTIONS: Record<string, Action> = {
  open: { id: "open", label: "Open on TV", icon: Play, done: "Opened" },
  stop: { id: "stop", label: "Force stop", icon: StopCircle, done: "Stopped" },
  clear: {
    id: "clearData",
    label: "Clear data",
    icon: Eraser,
    danger: true,
    done: "Cleared the data of",
    warn: (names) => ({ title: `Clear all data of ${names}?`, body: "Sign-ins, settings and downloads in it are deleted. This cannot be undone." }),
  },
  disable: {
    id: "disable",
    label: "Turn off",
    icon: Snowflake,
    done: "Turned off",
    warn: (names, apps) =>
      apps.some((a) => a.system)
        ? { title: `Turn off ${names}?`, body: `${known(apps)}Other parts of the TV may depend on a built-in app. You can turn it on again under Off.` }
        : { title: `Turn off ${names}?`, body: "It disappears from the home screen and cannot run. Its data stays. You can turn it on again under Off." },
  },
  enable: { id: "enable", label: "Turn on", icon: ArrowCounterClockwise, done: "Turned on" },
  uninstall: {
    id: "uninstall",
    label: "Uninstall",
    icon: Trash,
    danger: true,
    done: "Uninstalled",
    warn: (names) => ({ title: `Uninstall ${names}?`, body: "Its data on the TV is deleted too. Back it up first if you cannot download it again." }),
  },
  remove: {
    id: "uninstallSystem",
    label: "Remove",
    icon: Trash,
    danger: true,
    done: "Removed",
    warn: (names, apps) => ({
      title: `Remove ${names}?`,
      body: `${known(apps)}Removing the wrong built-in app can stop parts of the TV from working. Turning it off is safer. You can put it back under Removed, without its data.`,
    }),
  },
  putBack: { id: "putBack", label: "Put back", icon: ArrowCounterClockwise, done: "Put back" },
};

function actionsFor(app: AppInfo): Action[] {
  if (!app.installed) return [ACTIONS.putBack];
  const list: Action[] = [];
  if (app.enabled) {
    if (app.tv || app.launchable) list.push(ACTIONS.open);
    list.push(ACTIONS.stop, ACTIONS.disable);
  } else list.push(ACTIONS.enable);
  list.push(ACTIONS.clear, app.system ? ACTIONS.remove : ACTIONS.uninstall);
  return list;
}

async function perform(serial: string, apps: AppInfo[], action: Action) {
  const names = apps.length === 1 ? apps[0].label : plural(apps.length, "app");
  const warning = action.warn?.(names, apps);
  if (warning && !(await ask({ ...warning, confirm: action.label, danger: action.danger }))) return false;
  const failed: string[] = [];
  for (const app of apps) {
    try {
      const id = action.id === "uninstall" && app.system ? "uninstallSystem" : action.id;
      await api.appAction(serial, app.package, id);
    } catch (error) {
      failed.push(`${app.label}: ${errorText(error)}`);
    }
  }
  if (failed.length) toast.error(failed.join("\n"));
  else toast.success(`${action.done} ${names}`);
  if (action.id !== "open") void queryClient.invalidateQueries({ queryKey: ["tv", serial] });
  return failed.length === 0;
}

export function AppIcon({ data, size = 36 }: { data?: string; size?: number }) {
  return data ? (
    <img src={`data:image/png;base64,${data}`} alt="" width={size} height={size} className="shrink-0 rounded" />
  ) : (
    <span style={{ width: size, height: size }} className="shrink-0 rounded bg-raised" />
  );
}

function PermissionList({ serial, app }: { serial: string; app: AppInfo }) {
  const key = ["tv", serial, "permissions", app.package];
  const list = useQuery({ queryKey: key, queryFn: () => api.permissions(serial, app.package), enabled: app.installed });
  if (!app.installed) return null;
  if (list.isPending) return <Loading what="Reading permissions" />;
  if (list.isError) return <p className="py-4 text-muted">{errorText(list.error)}</p>;
  const changeable = list.data.filter((p) => p.changeable).sort((a, b) => a.name.localeCompare(b.name));
  const fixed = list.data.filter((p) => !p.changeable);
  const set = async (name: string, on: boolean) => {
    await attempt(api.setPermission(serial, app.package, name, on));
    await queryClient.invalidateQueries({ queryKey: key });
  };
  return (
    <>
      {changeable.length === 0 && <p className="text-muted">This app has no permissions you can change.</p>}
      {changeable.map((p) => (
        <div key={p.name} className="flex items-center justify-between gap-4 py-2">
          <div className="min-w-0">
            <div className="first-letter:uppercase">{p.label || p.name}</div>
            <div className="selectable truncate text-[13px] text-muted" title={p.name}>
              {p.name.replace("android.permission.", "")}
            </div>
          </div>
          <Switch label={p.label || p.name} checked={p.granted} onChange={(on) => void set(p.name, on)} />
        </div>
      ))}
      {fixed.length > 0 && (
        <details className="mt-2">
          <summary className="text-muted">{plural(fixed.length, "permission")} that Android does not let you change</summary>
          <ul className="selectable mt-2 space-y-1 text-[13px] text-muted">
            {fixed.map((p) => (
              <li key={p.name} className="break-all">
                {p.name.replace("android.permission.", "")}
              </li>
            ))}
          </ul>
        </details>
      )}
    </>
  );
}

function AccessList({ serial, app }: { serial: string; app: AppInfo }) {
  const key = ["tv", serial, "access", app.package];
  const list = useQuery({ queryKey: key, queryFn: () => api.access(serial, app.package), enabled: app.installed }).data;
  const shown = list?.filter((a) => a.permission === null || app.permissions.includes(a.permission)) ?? [];
  if (shown.length === 0) return null;
  const set = async (id: string, on: boolean) => {
    await attempt(api.setAccess(serial, app.package, id, on));
    await queryClient.invalidateQueries({ queryKey: key });
  };
  return (
    <>
      <h3 className="mb-1 mt-5 font-semibold">Special access</h3>
      {shown.map((a) => (
        <div key={a.id} className="flex items-center justify-between gap-4 py-2">
          {a.label}
          <Switch label={a.label} checked={a.allowed} onChange={(on) => void set(a.id, on)} />
        </div>
      ))}
    </>
  );
}

const VERDICTS: Record<Advice["verdict"], [string, string]> = {
  safe: ["Safe to turn off", "text-green"],
  optional: ["Your choice", "text-blue"],
  keep: ["Leave it on", "text-yellow"],
  unknown: ["Nothing is known about this app", "text-muted"],
};

function AdviceBox({ advice: { verdict, about, without, uad } }: { advice: Advice }) {
  const [title, color] = VERDICTS[verdict];
  return (
    <div className="selectable mt-4 rounded-lg bg-canvas px-4 py-3 leading-5">
      <div className={cx("font-medium", color)}>{title}</div>
      {about && <p className="mt-1 whitespace-pre-line">{about}</p>}
      {without && <p className="mt-1">{without}</p>}
      {uad && <p className="mt-1 text-[13px] text-muted">From Universal Android Debloater, whose list was made for phones.</p>}
    </div>
  );
}

export function AppDialog({ serial, app, icon, onClose }: { serial: string; app: AppInfo; icon?: string; onClose: () => void }) {
  const facts: [string, string][] = [
    ["Package", app.package],
    ["Version", app.versionName && `${app.versionName} (${app.versionCode})`],
    ["Size", app.size ? `${bytes(app.size)}${app.paths.length > 1 ? ` in ${app.paths.length} files` : ""}` : ""],
    ["Installed from", STORES[app.installer] ?? (app.installer || (app.system ? "Built in" : "A file"))],
    ["Updated", app.lastUpdate > 1e12 ? date(app.lastUpdate) : ""],
    ["Made for", app.targetSdk ? `Android API ${app.targetSdk}` : ""],
  ];
  return (
    <Modal
      wide
      onClose={onClose}
      title={
        <span className="flex items-center gap-3">
          <AppIcon data={icon} size={40} />
          {app.label}
        </span>
      }
    >
      <div className="min-h-0 overflow-y-auto px-5 pb-5 pt-4">
        <div className="flex flex-wrap gap-2">
          {actionsFor(app).map((a) => (
            <Button
              key={a.id}
              icon={a.icon}
              kind={a.danger ? "danger" : "plain"}
              onClick={() => void perform(serial, [app], a).then((ok) => ok && a.id !== "open" && a.id !== "stop" && onClose())}
            >
              {a.label}
            </Button>
          ))}
          {app.installed && (
            <Button
              onClick={() => {
                void attempt(api.backUp(serial, [app.package]));
                onClose();
              }}
            >
              Back up
            </Button>
          )}
        </div>
        {app.advice && <AdviceBox advice={app.advice} />}
        <dl className="mt-5 space-y-1.5">
          {facts
            .filter(([, v]) => v)
            .map(([name, value]) => (
              <div key={name} className="flex gap-4">
                <dt className="w-28 shrink-0 text-muted">{name}</dt>
                <dd className="selectable break-all">{value}</dd>
              </div>
            ))}
        </dl>
        <AccessList serial={serial} app={app} />
        <h3 className="mb-1 mt-5 font-semibold">Permissions</h3>
        <PermissionList serial={serial} app={app} />
      </div>
    </Modal>
  );
}

function matches(app: AppInfo, words: string[]) {
  return words.every((word) => {
    if (word.startsWith("perm:")) return app.permissions.some((p) => p.toLowerCase().includes(word.slice(5)));
    return app.label.toLowerCase().includes(word) || app.package.toLowerCase().includes(word);
  });
}

export function AppsPage({ serial }: { serial: string }) {
  const apps = useApps(serial);
  const icons = useIcons(serial).data;
  const catalog = useQuery({ queryKey: ["catalog"], queryFn: api.catalog, staleTime: Infinity }).data;
  const [filter, setFilter] = useState<Filter>("yours");
  const [search, setSearch] = useState("");
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [openPackage, setOpenPackage] = useState<string | null>(null);

  const found = useMemo(() => {
    const words = search.toLowerCase().split(/\s+/).filter(Boolean);
    return apps.data?.filter((a) => matches(a, words)) ?? [];
  }, [apps.data, search]);
  const rows = found.filter(FILTERS.find((f) => f.value === filter)!.test);
  const chosen = rows.filter((a) => picked.has(a.package));
  const opened = apps.data?.find((a) => a.package === openPackage);
  const retired = (catalog ?? []).flatMap((e) => e.retired.map((r) => ({ ...r, replacement: e.name }))).filter((r) => apps.data?.some((a) => a.package === r.package && a.installed));

  const toggle = (pkg: string, on: boolean) => {
    const next = new Set(picked);
    if (on) next.add(pkg);
    else next.delete(pkg);
    setPicked(next);
  };

  const install = async () => {
    const paths = await open({ multiple: true, title: "Install apps", filters: [{ name: "Android apps", extensions: ["apk", "apks", "xapk", "apkm"] }] });
    if (paths?.length) void attempt(api.installApps(serial, paths));
  };

  const bulk: Action[] = filter === "removed" ? [ACTIONS.putBack] : filter === "disabled" ? [ACTIONS.enable, ACTIONS.uninstall] : [ACTIONS.stop, ACTIONS.disable, filter === "system" ? ACTIONS.remove : ACTIONS.uninstall];

  return (
    <PageFrame
      title="Apps"
      actions={
        <>
          <Button onClick={() => useStore.getState().go("getApps")}>Get apps</Button>
          <Button kind="primary" icon={Plus} onClick={() => void install()}>
            Install from file
          </Button>
        </>
      }
      bar={
        <>
          <Segments
            label="Which apps"
            value={filter}
            onChange={(f) => {
              setFilter(f);
              setPicked(new Set());
            }}
            options={FILTERS.map((f) => ({ value: f.value, label: f.label, count: apps.data ? found.filter(f.test).length : undefined }))}
          />
          <SearchInput aria-label="Search apps" placeholder="Name, package or perm:camera" value={search} onChange={(e) => setSearch(e.target.value)} className="min-w-0 flex-1" />
        </>
      }
    >
      {retired.map((r) => (
        <Notice key={r.package} tone="red" action={<Button onClick={() => setOpenPackage(r.package)}>Show app</Button>}>
          {r.reason}
        </Notice>
      ))}
      {apps.isPending ? (
        <Loading what="Reading the app list" />
      ) : apps.isError ? (
        <Failed error={apps.error} retry={() => void apps.refetch()} />
      ) : rows.length === 0 ? (
        <Empty title={search ? "No app matches" : "Nothing here"}>
          {search ? "Try part of the name, or look under the other tabs." : filter === "removed" ? "Built-in apps you remove are listed here, so you can put them back." : filter === "disabled" ? "Apps you turn off are listed here." : "Drop an .apk file on this window to install it."}
        </Empty>
      ) : (
        <div className="overflow-hidden rounded-lg bg-panel">
          <div className="sticky top-0 z-10 flex h-12 items-center gap-3 border-b border-line bg-panel px-4">
            <Checkbox label="Select all" checked={chosen.length === rows.length} onChange={(on) => setPicked(new Set(on ? rows.map((a) => a.package) : []))} />
            {chosen.length === 0 ? (
              <span className="text-muted">Select apps to change several at once</span>
            ) : (
              <>
                <span className="flex-1 font-medium">{plural(chosen.length, "app")} selected</span>
                {filter !== "removed" && <Button onClick={() => void attempt(api.backUp(serial, chosen.map((a) => a.package)))}>Back up</Button>}
                {bulk.map((a) => (
                  <Button key={a.id} kind={a.danger ? "danger" : "plain"} onClick={() => void perform(serial, chosen, a).then(() => setPicked(new Set()))}>
                    {a.label}
                  </Button>
                ))}
              </>
            )}
          </div>
          <ul className="divide-y divide-line">
            {rows.map((app) => (
              <li key={app.package} className={cx("row-lazy flex items-center gap-3 px-4 hover:bg-raised/50", picked.has(app.package) && "bg-raised/60")}>
                <Checkbox label={`Select ${app.label}`} checked={picked.has(app.package)} onChange={(on) => toggle(app.package, on)} />
                <button type="button" onClick={() => setOpenPackage(app.package)} className="flex min-w-0 flex-1 items-center gap-3 py-2.5 text-left">
                  <AppIcon data={icons?.[app.package]} />
                  <span className="min-w-0 flex-1">
                    <span className="block truncate font-medium">{app.label}</span>
                    <span className="block truncate text-[13px] text-muted">{app.package}</span>
                  </span>
                  <span className="w-32 shrink-0 truncate text-right text-muted max-[1250px]:hidden">{app.versionName}</span>
                  <span className="w-18 shrink-0 text-right tabular-nums text-muted">{app.size ? bytes(app.size) : ""}</span>
                </button>
                <Menu
                  label={`Actions for ${app.label}`}
                  items={actionsFor(app).map((a) => ({ label: a.label, icon: a.icon, danger: a.danger, run: () => void perform(serial, [app], a) }))}
                />
              </li>
            ))}
          </ul>
        </div>
      )}
      {!apps.isPending && !apps.isError && (
        <p className="mt-3 flex items-center gap-2 text-[13px] text-muted">
          {filter === "system" && (
            <>
              Not sure what a built-in app does?
              <Button onClick={() => useStore.getState().go("debloat")}>Open Debloat</Button>
            </>
          )}
          <Button kind="quiet" className="ml-auto" onClick={() => void refreshTv()}>
            Refresh
          </Button>
        </p>
      )}
      {opened && <AppDialog serial={serial} app={opened} icon={icons?.[opened.package]} onClose={() => setOpenPackage(null)} />}
    </PageFrame>
  );
}
