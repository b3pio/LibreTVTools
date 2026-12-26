import {
  Archive,
  ArrowCircleUp,
  Broom,
  CaretUpDown,
  DownloadSimple,
  FolderSimple,
  GearSix,
  HouseLine,
  Info,
  SlidersHorizontal,
  SquaresFour,
  Terminal,
  type Icon,
} from "@phosphor-icons/react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useEffect, useState, type ComponentType, type FormEvent } from "react";
import { Toaster, toast } from "sonner";
import { Dock } from "./Dock";
import { JobStrip } from "./Jobs";
import { api, type Job, type Update } from "./lib/api";
import { bytes } from "./lib/format";
import {
  ask,
  attempt,
  lookForUpdate,
  queryClient,
  receiveJob,
  refreshTv,
  saveSettings,
  useDevices,
  useSettings,
  useStore,
  useVersion,
  type Page,
  type Question,
} from "./lib/state";
import { AdvancedPage } from "./pages/Advanced";
import { AppsPage } from "./pages/Apps";
import { BackupsPage } from "./pages/Backups";
import { DebloatPage } from "./pages/Debloat";
import { DevicesPage } from "./pages/Devices";
import { FilesPage } from "./pages/Files";
import { GetAppsPage } from "./pages/GetApps";
import { HomePage } from "./pages/Home";
import { OverviewPage } from "./pages/Overview";
import { SettingsPage } from "./pages/Settings";
import { TweaksPage } from "./pages/Tweaks";
import { Button, Empty, Input, Modal, WebLink, cx } from "./ui";

const TV_PAGES: Partial<Record<Page, { label: string; icon: Icon; view: ComponentType<{ serial: string }> }>> = {
  overview: { label: "Overview", icon: Info, view: OverviewPage },
  apps: { label: "Apps", icon: SquaresFour, view: AppsPage },
  debloat: { label: "Debloat", icon: Broom, view: DebloatPage },
  getApps: { label: "Get apps", icon: DownloadSimple, view: GetAppsPage },
  backups: { label: "Backups", icon: Archive, view: BackupsPage },
  files: { label: "Files", icon: FolderSimple, view: FilesPage },
  home: { label: "Home screen", icon: HouseLine, view: HomePage },
  tweaks: { label: "Tweaks", icon: SlidersHorizontal, view: TweaksPage },
  advanced: { label: "Advanced", icon: Terminal, view: AdvancedPage },
};

const isApp = (path: string) => /\.(apk|apks|xapk|apkm)$/i.test(path);

function NavButton({ label, icon: I, active, onClick }: { label: string; icon: Icon; active: boolean; onClick: () => void }) {
  return (
    <button
      type="button"
      aria-current={active ? "page" : undefined}
      onClick={onClick}
      className={cx("flex h-9 items-center gap-3 rounded-md px-3 font-medium", active ? "bg-raised text-text" : "text-muted hover:bg-panel hover:text-text")}
    >
      <I size={18} weight={active ? "fill" : "regular"} />
      {label}
    </button>
  );
}

function Nav() {
  const { page, serial, go, update } = useStore();
  const device = useDevices().data?.find((d) => d.serial === serial);
  const online = device?.state === "device";
  return (
    <nav aria-label="Pages" className="flex w-[216px] shrink-0 flex-col gap-0.5 border-r border-line p-3">
      <button
        type="button"
        aria-current={page === "devices" ? "page" : undefined}
        onClick={() => go("devices")}
        className={cx("mb-3 flex items-center gap-2 rounded-lg px-3 py-2.5 text-left", page === "devices" ? "bg-raised" : "bg-panel hover:bg-raised")}
      >
        <span className="min-w-0 flex-1">
          <span className="block truncate font-semibold">{serial ? device?.name || serial : "Choose a TV"}</span>
          <span className={cx("block truncate text-[13px]", serial && !online ? "text-red" : "text-muted")}>
            {serial ? (online ? serial : "Connection lost") : "Not connected"}
          </span>
        </span>
        <CaretUpDown size={16} className="shrink-0 text-muted" />
      </button>
      {Object.entries(TV_PAGES).map(([id, { label, icon }]) => (
        <NavButton key={id} label={label} icon={icon} active={page === id} onClick={() => go(id as Page)} />
      ))}
      <div className="flex-1" />
      {update && (
        <NavButton label={`Update to ${update.version}`} icon={ArrowCircleUp} active={false} onClick={() => useStore.setState({ updateOpen: true })} />
      )}
      <NavButton label="Settings" icon={GearSix} active={page === "settings"} onClick={() => go("settings")} />
    </nav>
  );
}

function Current() {
  const { page, serial, go } = useStore();
  if (page === "devices") return <DevicesPage />;
  if (page === "settings") return <SettingsPage />;
  const { view: View, label } = TV_PAGES[page]!;
  if (!serial) {
    return (
      <Empty
        title={`${label} needs a TV`}
        action={
          <Button kind="primary" onClick={() => go("devices")}>
            Choose a TV
          </Button>
        }
      >
        Connect to one first. It takes a minute the first time.
      </Empty>
    );
  }
  return <View key={serial} serial={serial} />;
}

function QuestionDialog({ question }: { question: Question }) {
  const [value, setValue] = useState(question.input?.value ?? "");
  const submit = (e: FormEvent) => {
    e.preventDefault();
    question.answer(question.input ? value.trim() : "yes");
  };
  return (
    <Modal title={question.title} onClose={() => question.answer(null)}>
      <form onSubmit={submit} className="px-5 pb-5 pt-2">
        {question.body && <p className="whitespace-pre-line leading-5 text-muted">{question.body}</p>}
        {question.input && (
          <Input aria-label={question.input.label} autoFocus value={value} onChange={(e) => setValue(e.target.value)} className="mt-3 w-full" />
        )}
        <div className="mt-5 flex justify-end gap-2">
          <Button onClick={() => question.answer(null)}>Cancel</Button>
          <Button type="submit" kind={question.danger ? "danger" : "primary"} disabled={!!question.input && !value.trim()}>
            {question.confirm}
          </Button>
        </div>
      </form>
    </Modal>
  );
}

function TrialDialog({ title, ends }: { title: string; ends: number }) {
  const [left, setLeft] = useState(() => Math.ceil((ends - Date.now()) / 1000));
  useEffect(() => {
    const timer = setInterval(() => setLeft(Math.max(0, Math.ceil((ends - Date.now()) / 1000))), 200);
    return () => clearInterval(timer);
  }, [ends]);
  const finish = async (keep: boolean) => {
    useStore.setState({ trial: null });
    const kept = await attempt(keep ? api.keepTweak() : api.undoTweak());
    if (keep && kept === false) toast.info("Too late: it was already put back.");
    void refreshTv();
  };
  return (
    <Modal title={`Is the TV still readable?`} onClose={() => void finish(false)}>
      <div className="px-5 pb-5 pt-2">
        <p className="leading-5 text-muted">
          {title} was changed. It goes back by itself in <span className="tabular-nums text-text">{left}</span> seconds, in case you cannot see the picture.
        </p>
        <div className="mt-5 flex justify-end gap-2">
          <Button onClick={() => void finish(false)}>Put it back</Button>
          <Button kind="primary" onClick={() => void finish(true)}>
            Keep it
          </Button>
        </div>
      </div>
    </Modal>
  );
}

function UpdateDialog({ update }: { update: Update }) {
  const current = useVersion();
  const close = () => useStore.setState({ updateOpen: false });
  const install = () => {
    close();
    void attempt<unknown>(update.size === null ? api.openWeb(update.page) : api.installUpdate());
  };
  const later = () => {
    close();
    void saveSettings({ laterUpdate: update.version });
  };
  return (
    <Modal title={`Libre TV Tools ${update.version} is available`} onClose={later}>
      <div className="flex min-h-0 flex-col px-5 pb-5 pt-2">
        <p className="leading-5 text-muted">
          You have version {current}.{" "}
          {update.size === null
            ? "This copy cannot replace itself, so the new version has to be downloaded by hand."
            : `The download is ${bytes(update.size)}. The app installs it and restarts.`}
          {update.password && update.size !== null && " Your computer asks for the password of an administrator."}
        </p>
        {update.notes && (
          <pre className="selectable mt-3 max-h-64 overflow-auto whitespace-pre-wrap rounded-md bg-canvas px-3 py-2 font-sans leading-5">{update.notes}</pre>
        )}
        <div className="mt-5 flex items-center justify-end gap-2">
          <WebLink href={update.page} className="mr-auto">
            See it on GitHub
          </WebLink>
          <Button onClick={later}>Later</Button>
          <Button kind="primary" onClick={install}>
            {update.size === null ? "Open the download page" : "Update now"}
          </Button>
        </div>
      </div>
    </Modal>
  );
}

function useUpdateCheck() {
  const wanted = useSettings().data?.checkUpdates;
  const [checked, setChecked] = useState(false);
  useEffect(() => {
    if (checked || wanted === undefined) return;
    setChecked(true);
    if (wanted) void lookForUpdate(false);
  }, [wanted, checked]);
}

function useEvents() {
  useEffect(() => {
    void api.jobs().then((jobs) => jobs.forEach(receiveJob));
    const off = [
      listen<Job>("job", (e) => receiveJob(e.payload)),
      listen("trial-undone", () => {
        if (useStore.getState().trial) toast.info("The old setting is back.");
        useStore.setState({ trial: null });
        void refreshTv();
      }),
      listen("close-asked", async () => {
        const yes = await ask({
          title: "Stop and close?",
          body: "Work is still running on the TV. Closing stops it first.",
          confirm: "Stop and close",
          danger: true,
        });
        if (yes) void api.stopAndQuit();
      }),
    ];
    return () => off.forEach((promise) => void promise.then((stop) => stop()));
  }, []);
}

function useDrop() {
  const [over, setOver] = useState(false);
  useEffect(() => {
    const off = getCurrentWebview().onDragDropEvent(({ payload }) => {
      setOver(payload.type === "enter" || payload.type === "over");
      if (payload.type !== "drop" || payload.paths.length === 0) return;
      const { serial, page, filesPath } = useStore.getState();
      if (!serial) toast.error("Connect to a TV first.");
      else if (page === "files") void attempt(api.push(serial, payload.paths, filesPath));
      else if (payload.paths.every(isApp)) void attempt(api.installApps(serial, payload.paths));
      else toast.error("Only app files can be installed. Open Files to copy other files to the TV.");
    });
    return () => void off.then((stop) => stop());
  }, []);
  return over;
}

function useTheme() {
  const theme = useSettings().data?.theme;
  useEffect(() => {
    const media = matchMedia("(prefers-color-scheme: light)");
    const apply = () => {
      const light = theme === "light" || (theme === "system" && media.matches);
      document.documentElement.dataset.theme = light ? "light" : "dark";
    };
    apply();
    media.addEventListener("change", apply);
    return () => media.removeEventListener("change", apply);
  }, [theme]);
}

/** Picks up where the user left off when the TV used last is still connected. */
function useFirstDevice() {
  const { data } = useDevices();
  const [checked, setChecked] = useState(false);
  useEffect(() => {
    if (checked || !data) return;
    setChecked(true);
    const ready = data.find((d) => d.saved && d.state === "device");
    if (ready && !useStore.getState().serial) {
      useStore.getState().select(ready.serial);
      useStore.getState().go("overview");
    }
  }, [data, checked]);
}

export function App() {
  useEvents();
  useTheme();
  useFirstDevice();
  useUpdateCheck();
  const over = useDrop();
  const { question, trial, page, filesPath, update, updateOpen } = useStore();
  return (
    <div className="flex h-full">
      <Nav />
      <div className="flex min-w-0 flex-1 flex-col">
        <main className="min-h-0 flex-1">
          <Current />
        </main>
        <JobStrip />
      </div>
      <Dock />
      {question && <QuestionDialog key={question.title} question={question} />}
      {trial && <TrialDialog {...trial} />}
      {update && updateOpen && <UpdateDialog update={update} />}
      {over && (
        <div className="pointer-events-none fixed inset-0 z-50 flex items-center justify-center bg-canvas/85 text-xl font-semibold">
          {page === "files" ? `Drop to copy to ${filesPath}` : "Drop app files to install them"}
        </div>
      )}
      <Toaster
        position="bottom-left"
        theme={document.documentElement.dataset.theme === "light" ? "light" : "dark"}
        toastOptions={{ style: { background: "var(--raised)", color: "var(--text)", border: "1px solid var(--line)", fontFamily: "inherit" }, duration: 6000 }}
      />
    </div>
  );
}

Object.assign(window, { __tv: { useStore, queryClient, api } });
