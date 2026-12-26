import {
  ArrowUUpLeft,
  Camera,
  CaretDown,
  CaretLeft,
  CaretRight,
  CaretUp,
  FastForward,
  Gear,
  House,
  List,
  Minus,
  Monitor,
  Pause,
  Play,
  PlayPause,
  Plus,
  Power,
  Record,
  Rewind,
  SpeakerHigh,
  SpeakerX,
  type Icon,
} from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { useCallback, useEffect, useRef, useState, type FormEvent, type KeyboardEvent } from "react";
import { toast } from "sonner";
import { api, type Media } from "./lib/api";
import { attempt, errorText, queryClient, refreshTv, saveSettings, showError, useApps, useDevices, useSettings, useStatus, useStore } from "./lib/state";
import { Button, Input, Menu, Select, cx } from "./ui";

const KEYBOARD: Record<string, string> = {
  ArrowUp: "DPAD_UP",
  ArrowDown: "DPAD_DOWN",
  ArrowLeft: "DPAD_LEFT",
  ArrowRight: "DPAD_RIGHT",
  Enter: "DPAD_CENTER",
  Escape: "BACK",
  Backspace: "DEL",
  Home: "HOME",
  PageUp: "PAGE_UP",
  PageDown: "PAGE_DOWN",
  F1: "MENU",
};

const IDLE_REFRESH = 3000;
const AFTER_KEY = 450;
const LONG_PRESS = 600;

function useScreen(serial: string | null, live: boolean) {
  const [image, setImage] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const timer = useRef<number>(undefined);
  const busy = useRef(false);
  const again = useRef(false);

  const refresh = useCallback(async () => {
    window.clearTimeout(timer.current);
    if (!serial) return;
    if (busy.current) {
      again.current = true;
      return;
    }
    busy.current = true;
    again.current = false;
    try {
      const url = URL.createObjectURL(new Blob([await api.screenshot(serial)], { type: "image/png" }));
      setProblem(null);
      setImage((old) => {
        if (old) URL.revokeObjectURL(old);
        return url;
      });
    } catch (error) {
      setProblem(errorText(error));
    }
    busy.current = false;
    if (useStore.getState().serial !== serial) return;
    if (again.current) void refresh();
    else if (live && !document.hidden) timer.current = window.setTimeout(refresh, IDLE_REFRESH);
  }, [serial, live]);

  useEffect(() => {
    if (live) void refresh();
    const wake = () => live && !document.hidden && void refresh();
    document.addEventListener("visibilitychange", wake);
    return () => {
      window.clearTimeout(timer.current);
      document.removeEventListener("visibilitychange", wake);
    };
  }, [refresh, live]);

  useEffect(() => setImage(null), [serial]);

  const soon = useCallback(() => {
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(refresh, AFTER_KEY);
  }, [refresh]);

  return { image, problem, refresh, soon };
}

function useKeys(serial: string | null, after: () => void) {
  const queue = useRef(Promise.resolve());
  return useCallback(
    (key: string, long = false) => {
      if (!serial) return;
      queue.current = queue.current.then(() => api.key(serial, key, long)).then(after, showError);
    },
    [serial, after],
  );
}

type Press = (key: string, long?: boolean) => void;

function Key({ name, code, press, icon: I, className, size = 18, children }: { name: string; code: string; press: Press; icon?: Icon; className?: string; size?: number; children?: React.ReactNode }) {
  const timer = useRef<number>(undefined);
  const held = useRef(false);
  const down = () => {
    held.current = false;
    timer.current = window.setTimeout(() => {
      held.current = true;
      press(code, true);
    }, LONG_PRESS);
  };
  return (
    <button
      type="button"
      title={`${name} (hold for a long press)`}
      aria-label={name}
      onPointerDown={down}
      onPointerUp={() => window.clearTimeout(timer.current)}
      onPointerLeave={() => window.clearTimeout(timer.current)}
      onClick={() => !held.current && press(code)}
      className={cx("flex items-center justify-center transition-colors hover:bg-hover active:bg-blue active:text-on-accent", className)}
    >
      {I ? <I size={size} weight="bold" /> : children}
    </button>
  );
}

const LED = { awake: "bg-green", dreaming: "bg-yellow", asleep: "bg-red", unknown: "bg-muted" };
const POWER = { awake: "On", dreaming: "Screensaver", asleep: "Standby", unknown: "Connected" };

function Television({ serial, press, screen, type }: { serial: string | null; press: Press; screen: ReturnType<typeof useScreen>; type: (text: string) => void }) {
  const status = useStatus(serial);
  const device = useDevices().data?.find((d) => d.serial === serial);
  const power = status.data?.power ?? "unknown";
  const [focused, setFocused] = useState(false);

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.ctrlKey || e.metaKey || e.altKey || e.key === "Tab") return;
    const code = KEYBOARD[e.key];
    if (code) press(code);
    else if (e.key.length === 1) type(e.key);
    else return;
    e.preventDefault();
  };

  return (
    <div>
      <div
        tabIndex={serial ? 0 : -1}
        role="application"
        aria-label="TV screen. Arrow keys, Enter and Escape go to the TV while this is focused."
        onKeyDown={onKeyDown}
        onFocus={() => setFocused(true)}
        onBlur={() => setFocused(false)}
        onClick={(e) => e.currentTarget.focus()}
        className={cx("rounded-md bg-shell p-1.5 pb-0 outline-offset-2", focused && "outline-2 outline-blue")}
      >
        <div className="flex aspect-video items-center justify-center overflow-hidden rounded-sm bg-black">
          {serial && screen.image ? (
            <img src={screen.image} alt="What the TV shows now" draggable={false} className="size-full object-contain" />
          ) : (
            <span className="px-6 text-center text-[13px] leading-5 text-[#9aa5c0]">
              {!serial ? "No TV connected" : (screen.problem ?? "The picture appears here")}
            </span>
          )}
        </div>
        <div className="flex h-5 items-center justify-center">
          <span className={cx("size-1.5 rounded-full", serial ? LED[power] : "bg-[#3b4256]")} />
        </div>
      </div>
      <div className="mt-2 flex items-baseline justify-between gap-3 text-[13px]">
        <span className="truncate font-medium">{device?.name || serial || "Nothing selected"}</span>
        {serial && <span className="shrink-0 text-muted">{focused ? "Keyboard goes to TV" : POWER[power]}</span>}
      </div>
    </div>
  );
}

function NowPlaying({ serial }: { serial: string }) {
  const key = ["tv", serial, "media"];
  const { data } = useQuery({ queryKey: key, queryFn: () => api.media(serial), refetchInterval: 5000 });
  const apps = useApps(serial).data;
  const [level, setLevel] = useState<number | null>(null);
  if (!data) return null;
  const { playing, volume } = data;
  const send = async () => {
    if (level === null) return;
    const now = await attempt(api.setVolume(serial, level));
    if (now) queryClient.setQueryData<Media>(key, { ...data, volume: now });
    setLevel(null);
  };
  return (
    <div className="flex flex-col gap-3">
      {playing && (
        <div className="min-w-0 text-[13px] leading-5">
          <div className="truncate font-medium" title={playing.title}>
            {playing.title || "Playing"}
          </div>
          <div className="truncate text-muted">
            {apps?.find((a) => a.package === playing.package)?.label ?? playing.package}
            {playing.paused && ", paused"}
          </div>
        </div>
      )}
      {volume && (
        <label className="flex items-center gap-3">
          <SpeakerHigh size={16} className="shrink-0 text-muted" />
          <input
            type="range"
            aria-label="Volume"
            min={0}
            max={volume.max}
            value={level ?? volume.level}
            onChange={(e) => setLevel(Number(e.target.value))}
            onPointerUp={() => void send()}
            onKeyUp={() => void send()}
            className="min-w-0 flex-1 accent-blue"
          />
          <span className="w-6 text-right text-[13px] tabular-nums text-muted">{level ?? volume.level}</span>
        </label>
      )}
    </div>
  );
}

const SEND_MODES = [
  { value: "type", label: "Type" },
  { value: "search", label: "Search" },
  { value: "link", label: "Open link" },
];
const PLACEHOLDER: Record<string, string> = {
  type: "Text to type",
  search: "Film, series or app",
  link: "https://",
};

function SendBox({ serial, after }: { serial: string; after: () => void }) {
  const [mode, setMode] = useState("type");
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);

  const send = async (e: FormEvent) => {
    e.preventDefault();
    if (!text.trim()) return;
    setBusy(true);
    try {
      if (mode === "type") await api.typeText(serial, text);
      else if (mode === "search") await api.search(serial, text);
      else await api.openLink(serial, text);
      setText("");
      after();
    } catch (error) {
      showError(error);
    }
    setBusy(false);
  };

  return (
    <form onSubmit={send} className="flex flex-col gap-2">
      <div className="flex gap-2">
        <Select label="What to do with the text" value={mode} options={SEND_MODES} onChange={setMode} className="w-[104px]" />
        <Input
          aria-label="Text to send to the TV"
          value={text}
          onChange={(e) => setText(e.target.value)}
          placeholder={PLACEHOLDER[mode]}
          className="flex-1"
        />
        <Button type="submit" kind="primary" busy={busy} disabled={!text.trim()}>
          Send
        </Button>
      </div>
    </form>
  );
}

export function Dock() {
  const selected = useStore((s) => s.serial);
  const devices = useDevices().data;
  const serial = devices?.some((d) => d.serial === selected && d.state === "device") ? selected : null;
  const live = useSettings().data?.liveScreen ?? true;
  const screen = useScreen(serial, live);
  const after = useCallback(() => {
    if (live) screen.soon();
  }, [live, screen]);
  const press = useKeys(serial, after);

  const typing = useRef("");
  const typeTimer = useRef<number>(undefined);
  const type = (text: string) => {
    typing.current += text;
    window.clearTimeout(typeTimer.current);
    typeTimer.current = window.setTimeout(() => {
      const all = typing.current;
      typing.current = "";
      if (serial) api.typeText(serial, all).then(after, showError);
    }, 250);
  };

  const photo = async () => {
    const path = await attempt(api.saveScreenshot(serial!));
    if (path) toast.success("Screenshot saved", { action: { label: "Show", onClick: () => void attempt(api.showInFolder(path)) } });
  };

  const round = "size-11 rounded-full bg-raised";

  return (
    <aside aria-label="Remote" className="flex w-[348px] shrink-0 flex-col gap-4 overflow-y-auto border-l border-line p-5">
      <Television serial={serial} press={press} screen={screen} type={type} />

      <div className="flex items-center gap-2">
        <Button icon={live ? Pause : Play} title={live ? "Pause the live picture" : "Show the live picture"} aria-label={live ? "Pause the live picture" : "Show the live picture"} onClick={() => void saveSettings({ liveScreen: !live })} />
        <Button icon={Camera} disabled={!serial} title="Save a screenshot" aria-label="Save a screenshot" onClick={photo} />
        <div className="flex-1" />
        {serial && (
          <>
            <Menu
              label="Record"
              items={[
                { label: "Without sound, up to 3 minutes", run: () => void attempt(api.record(serial)) },
                { label: "With sound, using scrcpy", run: () => void attempt(api.mirror(serial, true)) },
              ]}
            >
              <Record size={16} weight="fill" className="text-red" />
              Record
            </Menu>
            <Button icon={Monitor} onClick={() => void attempt(api.mirror(serial, false))}>
              Mirror
            </Button>
          </>
        )}
      </div>

      <fieldset disabled={!serial} className="flex flex-col items-center gap-4 rounded-2xl bg-panel px-5 py-5 disabled:opacity-45">
        <div className="flex w-full items-center justify-between">
          <Key name="Power" code="POWER" press={press} icon={Power} className={cx(round, "text-red")} />
          <Key name="TV settings" code="SETTINGS" press={press} icon={Gear} className={round} />
          <Key name="Menu" code="MENU" press={press} icon={List} className={round} />
        </div>

        <div className="relative size-44 overflow-hidden rounded-full bg-raised">
          <Key name="Up" code="DPAD_UP" press={press} icon={CaretUp} className="absolute inset-x-11 top-0 h-13 rounded-t-full" />
          <Key name="Down" code="DPAD_DOWN" press={press} icon={CaretDown} className="absolute inset-x-11 bottom-0 h-13 rounded-b-full" />
          <Key name="Left" code="DPAD_LEFT" press={press} icon={CaretLeft} className="absolute inset-y-11 left-0 w-13 rounded-l-full" />
          <Key name="Right" code="DPAD_RIGHT" press={press} icon={CaretRight} className="absolute inset-y-11 right-0 w-13 rounded-r-full" />
          <Key name="OK" code="DPAD_CENTER" press={press} className="absolute inset-[54px] rounded-full bg-panel font-semibold">
            OK
          </Key>
        </div>

        <div className="flex w-full items-center justify-between">
          <Key name="Back" code="BACK" press={press} icon={ArrowUUpLeft} className={round} />
          <Key name="Home" code="HOME" press={press} icon={House} className={round} />
          <Key name="Mute" code="VOLUME_MUTE" press={press} icon={SpeakerX} className={round} />
        </div>

        <div className="flex w-full items-center justify-between gap-3">
          <div className="flex overflow-hidden rounded-full bg-raised">
            <Key name="Volume down" code="VOLUME_DOWN" press={press} icon={Minus} size={15} className="h-9 w-12" />
            <Key name="Volume up" code="VOLUME_UP" press={press} icon={Plus} size={15} className="h-9 w-12" />
          </div>
          <div className="flex overflow-hidden rounded-full bg-raised">
            <Key name="Rewind" code="MEDIA_REWIND" press={press} icon={Rewind} size={15} className="h-9 w-10" />
            <Key name="Play or pause" code="MEDIA_PLAY_PAUSE" press={press} icon={PlayPause} size={15} className="h-9 w-10" />
            <Key name="Fast forward" code="MEDIA_FAST_FORWARD" press={press} icon={FastForward} size={15} className="h-9 w-10" />
          </div>
        </div>

        <div className="flex w-full justify-between px-1">
          {(["RED", "GREEN", "YELLOW", "BLUE"] as const).map((c) => (
            <Key
              key={c}
              name={`${c[0]}${c.slice(1).toLowerCase()} key`}
              code={`PROG_${c}`}
              press={press}
              className={cx("h-3.5 w-12 rounded-full hover:brightness-110", { RED: "bg-red", GREEN: "bg-green", YELLOW: "bg-[#f5d35c]", BLUE: "bg-blue" }[c])}
            />
          ))}
        </div>
      </fieldset>

      {serial && (
        <>
          <NowPlaying serial={serial} />
          <SendBox serial={serial} after={after} />
          <p className="text-[13px] leading-5 text-muted">
            Click the picture to use your keyboard: arrows, Enter, Esc for Back, and typing. Protected video shows as black.
          </p>
        </>
      )}
      {!serial && selected && (
        <Button
          onClick={() =>
            void attempt(api.connect(selected)).then((found) => {
              if (found) void refreshTv();
            })
          }
        >
          Reconnect
        </Button>
      )}
    </aside>
  );
}
