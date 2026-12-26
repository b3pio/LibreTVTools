import { Copy, DownloadSimple, File, FolderPlus, FolderSimple, PencilSimple, Play, Scissors, Trash, UploadSimple } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { open } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { api, type FileEntry } from "../lib/api";
import { bytes, dateTime, plural } from "../lib/format";
import { ask, attempt, useStore } from "../lib/state";
import { Button, Checkbox, Empty, Failed, Loading, Menu, Notice, PageFrame, Select, cx } from "../ui";

export function FilesPage({ serial }: { serial: string }) {
  const path = useStore((s) => s.filesPath);
  const roots = useQuery({ queryKey: ["tv", serial, "roots"], queryFn: () => api.roots(serial) }).data ?? [{ name: "Internal storage", path: "/sdcard" }];
  const list = useQuery({ queryKey: ["tv", serial, "files", path], queryFn: () => api.folder(serial, path), staleTime: 0 });
  const [picked, setPicked] = useState<Set<string>>(new Set());

  const [held, setHeld] = useState<{ paths: string[]; keep: boolean } | null>(null);

  const root = roots.find((r) => path === r.path || path.startsWith(`${r.path}/`)) ?? roots[0];
  const parts = path.slice(root.path.length).split("/").filter(Boolean);
  const chosen = list.data?.filter((e) => picked.has(e.path)) ?? [];

  const go = (to: string) => {
    useStore.setState({ filesPath: to });
    setPicked(new Set());
  };
  const reload = () => {
    setPicked(new Set());
    void list.refetch();
  };
  const upload = async () => {
    const paths = await open({ multiple: true, title: "Copy to the TV" });
    if (paths?.length) void attempt(api.push(serial, paths, path));
  };
  const download = async (entries: FileEntry[]) => {
    const folder = await open({ directory: true, title: "Copy to this computer" });
    if (folder) void attempt(api.pull(serial, entries.map((e) => e.path), folder));
  };
  const remove = async (entries: FileEntry[]) => {
    const name = entries.length === 1 ? entries[0].name : plural(entries.length, "item");
    const yes = await ask({ title: `Delete ${name}?`, body: "It is deleted from the TV for good. There is no recycle bin.", confirm: "Delete", danger: true });
    if (yes) await attempt(api.deleteFiles(serial, entries.map((e) => e.path)), `Deleted ${name}`).then(reload);
  };
  const named = async (title: string, confirm: string, value: string, run: (name: string) => Promise<void>) => {
    const name = await ask({ title, body: "", confirm, input: { label: "Name", value } });
    if (!name || name === value) return;
    if (name.includes("/")) await attempt(Promise.reject("A name cannot contain a slash."));
    else await attempt(run(name)).then(reload);
  };
  const hold = (entries: FileEntry[], keep: boolean) => {
    setHeld({ paths: entries.map((e) => e.path), keep });
    setPicked(new Set());
  };
  const place = () => {
    if (held) void attempt(api.transfer(serial, held.paths, path, held.keep));
    setHeld(null);
  };
  const toggle = (id: string, on: boolean) => {
    const next = new Set(picked);
    if (on) next.add(id);
    else next.delete(id);
    setPicked(next);
  };

  return (
    <PageFrame
      title="Files"
      actions={
        <>
          <Button icon={FolderPlus} onClick={() => void named("New folder", "Create", "", (name) => api.makeFolder(serial, `${path}/${name}`))}>
            New folder
          </Button>
          <Button kind="primary" icon={UploadSimple} onClick={() => void upload()}>
            Copy to TV
          </Button>
        </>
      }
      bar={
        <>
          {roots.length > 1 ? (
            <Select label="Storage" value={root.path} options={roots.map((r) => ({ value: r.path, label: r.name }))} onChange={go} />
          ) : (
            <Button kind="quiet" onClick={() => go(root.path)}>
              {root.name}
            </Button>
          )}
          <nav aria-label="Folder" className="flex min-w-0 flex-wrap items-center">
            {parts.map((part, i) => {
              const to = `${root.path}/${parts.slice(0, i + 1).join("/")}`;
              return (
                <span key={to} className="flex items-center text-muted">
                  /
                  <Button kind="quiet" className={cx("px-2", i === parts.length - 1 && "text-text")} onClick={() => go(to)}>
                    {part}
                  </Button>
                </span>
              );
            })}
          </nav>
        </>
      }
    >
      {held && (
        <Notice
          tone="blue"
          action={
            <>
              <Button kind="quiet" onClick={() => setHeld(null)}>
                Cancel
              </Button>
              <Button kind="primary" disabled={held.paths.every((p) => p.slice(0, p.lastIndexOf("/")) === path)} onClick={place}>
                {held.keep ? "Copy here" : "Move here"}
              </Button>
            </>
          }
        >
          Open the folder where {held.paths.length === 1 ? held.paths[0].split("/").pop() : plural(held.paths.length, "item")} should go.
        </Notice>
      )}
      {list.isPending ? (
        <Loading what="Reading the folder" />
      ) : list.isError ? (
        <Failed error={list.error} retry={() => void list.refetch()} />
      ) : list.data.length === 0 ? (
        <Empty title="This folder is empty">Drop files on this window to copy them here.</Empty>
      ) : (
        <div className="overflow-hidden rounded-lg bg-panel">
          <div className="sticky top-0 z-10 flex h-12 items-center gap-3 border-b border-line bg-panel px-4">
            <Checkbox label="Select all" checked={chosen.length === list.data.length} onChange={(on) => setPicked(new Set(on ? list.data.map((e) => e.path) : []))} />
            {chosen.length === 0 ? (
              <span className="text-muted">{plural(list.data.length, "item")}</span>
            ) : (
              <>
                <span className="flex-1 font-medium">{chosen.length} selected</span>
                <Button icon={Copy} title="Copy to another folder on the TV" onClick={() => hold(chosen, true)}>
                  Copy
                </Button>
                <Button icon={Scissors} title="Move to another folder on the TV" onClick={() => hold(chosen, false)}>
                  Move
                </Button>
                <Button icon={DownloadSimple} onClick={() => void download(chosen)}>
                  Copy to computer
                </Button>
                <Button kind="danger" icon={Trash} onClick={() => void remove(chosen)}>
                  Delete
                </Button>
              </>
            )}
          </div>
          <ul className="divide-y divide-line">
            {list.data.map((e) => {
              const I = e.folder ? FolderSimple : File;
              return (
                <li key={e.path} className={cx("row-lazy flex items-center gap-3 px-4 hover:bg-raised/50", picked.has(e.path) && "bg-raised/60")}>
                  <Checkbox label={`Select ${e.name}`} checked={picked.has(e.path)} onChange={(on) => toggle(e.path, on)} />
                  <button type="button" onClick={() => (e.folder ? go(e.path) : toggle(e.path, !picked.has(e.path)))} className="flex h-11 min-w-0 flex-1 items-center gap-3 text-left">
                    <I size={20} weight={e.folder ? "fill" : "regular"} className={e.folder ? "text-blue" : "text-muted"} />
                    <span className="min-w-0 flex-1 truncate" title={e.name}>
                      {e.name}
                    </span>
                    <span className="w-20 shrink-0 text-right tabular-nums text-muted">{e.folder ? "" : bytes(e.size)}</span>
                    <span className="w-44 shrink-0 text-right tabular-nums text-muted max-[1250px]:hidden">{dateTime(e.modified * 1000)}</span>
                  </button>
                  <Menu
                    label={`Actions for ${e.name}`}
                    items={[
                      ...(e.folder ? [] : [{ label: "Open on TV", icon: Play, run: () => void attempt(api.openFile(serial, e.path)) }]),
                      { label: "Copy to another folder", icon: Copy, run: () => hold([e], true) },
                      { label: "Move to another folder", icon: Scissors, run: () => hold([e], false) },
                      { label: "Copy to computer", icon: DownloadSimple, run: () => void download([e]) },
                      { label: "Rename", icon: PencilSimple, run: () => void named(`Rename ${e.name}`, "Rename", e.name, (name) => api.renameFile(serial, e.path, `${path}/${name}`)) },
                      { label: "Delete", icon: Trash, danger: true, run: () => void remove([e]) },
                    ]}
                  />
                </li>
              );
            })}
          </ul>
        </div>
      )}
    </PageFrame>
  );
}
