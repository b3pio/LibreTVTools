import { QueryClient, useQuery } from "@tanstack/react-query";
import { getVersion } from "@tauri-apps/api/app";
import { toast } from "sonner";
import { create } from "zustand";
import { api, type Job, type Settings, type Update } from "./api";

export type Page =
  | "devices"
  | "overview"
  | "apps"
  | "debloat"
  | "getApps"
  | "backups"
  | "files"
  | "tweaks"
  | "home"
  | "advanced"
  | "settings";

export interface Question {
  title: string;
  body: string;
  confirm: string;
  danger?: boolean;
  /** Shows a text field; the answer is what was typed. */
  input?: { label: string; value: string };
  answer: (value: string | null) => void;
}

interface State {
  page: Page;
  serial: string | null;
  jobs: Job[];
  question: Question | null;
  trial: { title: string; ends: number } | null;
  filesPath: string;
  update: Update | null;
  updateOpen: boolean;
  go: (page: Page) => void;
  select: (serial: string | null) => void;
}

export const useStore = create<State>((set) => ({
  page: "devices",
  serial: null,
  jobs: [],
  question: null,
  trial: null,
  filesPath: "/sdcard",
  update: null,
  updateOpen: false,
  go: (page) => set({ page }),
  select: (serial) => set({ serial, filesPath: "/sdcard" }),
}));

export const queryClient = new QueryClient({
  defaultOptions: { queries: { retry: false, staleTime: 30_000, refetchOnWindowFocus: false } },
});

export const errorText = (error: unknown) => (error instanceof Error ? error.message : String(error));

export function showError(error: unknown) {
  toast.error(errorText(error));
}

/** Runs something the user asked for and says how it went. */
export async function attempt<T>(work: Promise<T>, done?: string): Promise<T | undefined> {
  try {
    const result = await work;
    if (done) toast.success(done);
    return result;
  } catch (error) {
    showError(error);
    return undefined;
  }
}

export function ask(question: Omit<Question, "answer">): Promise<string | null> {
  return new Promise((resolve) => {
    useStore.setState({
      question: {
        ...question,
        answer: (value) => {
          useStore.setState({ question: null });
          resolve(value);
        },
      },
    });
  });
}

export const useDevices = () =>
  useQuery({ queryKey: ["devices"], queryFn: api.devices, refetchInterval: 4000, staleTime: 0 });

export const useSettings = () => useQuery({ queryKey: ["settings"], queryFn: api.settings, staleTime: Infinity });

let saving: Promise<unknown> = Promise.resolve();

/** One at a time: the whole set is sent, so two saves at once would undo each other. */
export function saveSettings(change: Partial<Settings>) {
  const next = saving.then(() => save(change));
  saving = next;
  return next;
}

async function save(change: Partial<Settings>) {
  const current = queryClient.getQueryData<Settings>(["settings"]) ?? (await attempt(api.settings()));
  if (!current) return;
  const saved = await attempt(api.saveSettings({ ...current, ...change }));
  if (saved) {
    queryClient.setQueryData(["settings"], saved);
    queryClient.invalidateQueries({ queryKey: ["adb"] });
    queryClient.invalidateQueries({ queryKey: ["backups"] });
  }
}

export const useVersion = () => useQuery({ queryKey: ["version"], queryFn: getVersion, staleTime: Infinity }).data;

/** At the start of the app it stays silent about problems, and about a version the user already put off. */
export async function lookForUpdate(asked: boolean) {
  const search = api.findUpdate();
  const update = asked ? await attempt(search) : await search.catch(() => null);
  if (update === undefined) return;
  if (asked && !update) toast.success("You have the newest version.");
  const { laterUpdate } = await api.settings();
  useStore.setState({ update, updateOpen: !!update && (asked || update.version !== laterUpdate) });
}

export const useApps = (serial: string | null) =>
  useQuery({ queryKey: ["tv", serial, "apps"], queryFn: () => api.apps(serial!), enabled: !!serial });

export const useIcons = (serial: string | null) =>
  useQuery({ queryKey: ["tv", serial, "icons"], queryFn: () => api.icons(serial!), enabled: !!serial });

export const useStatus = (serial: string | null) =>
  useQuery({ queryKey: ["tv", serial, "status"], queryFn: () => api.status(serial!), enabled: !!serial, refetchInterval: 15_000 });

export const refreshTv = () => queryClient.invalidateQueries({ queryKey: ["tv"] });

export function receiveJob(job: Job) {
  const jobs = useStore.getState().jobs;
  const known = jobs.some((j) => j.id === job.id);
  useStore.setState({ jobs: known ? jobs.map((j) => (j.id === job.id ? job : j)) : [...jobs, job] });
  if (job.state === "done" || job.state === "failed" || job.state === "cancelled") {
    queryClient.invalidateQueries();
  }
}
