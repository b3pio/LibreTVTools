import { CaretRight } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { api, type Backup } from "../lib/api";
import { bytes, dateTime, plural } from "../lib/format";
import { attempt, saveSettings, useApps, useSettings, useStore } from "../lib/state";
import { Button, Checkbox, Empty, Failed, Loading, PageFrame, Rows, cx } from "../ui";

/** Backup_2025-12-10_20-44 when the old tool made it, so there is no exact date inside. */
function backupDate(backup: Backup) {
  if (backup.created) return dateTime(backup.created);
  const m = backup.name.match(/(\d{4}-\d\d-\d\d)_(\d\d)-(\d\d)/);
  return m ? dateTime(`${m[1]}T${m[2]}:${m[3]}`) : backup.name;
}

function BackupRow({ serial, backup, onTv }: { serial: string; backup: Backup; onTv: Set<string> }) {
  const [open, setOpen] = useState(false);
  const missing = backup.apps.filter((a) => !onTv.has(a.package)).map((a) => a.package);
  const [changed, setChanged] = useState<Set<string> | null>(null);
  const picked = changed ?? new Set(missing);
  const size = backup.apps.reduce((sum, a) => sum + a.size, 0);

  const toggle = (pkg: string, on: boolean) => {
    const next = new Set(picked);
    if (on) next.add(pkg);
    else next.delete(pkg);
    setChanged(next);
  };

  return (
    <div>
      <div className="flex items-center gap-3 px-4 py-3">
        <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="flex min-w-0 flex-1 items-center gap-3 text-left">
          <CaretRight size={14} className={cx("shrink-0 text-muted transition-transform", open && "rotate-90")} />
          <span className="min-w-0">
            <span className="block font-medium">{backupDate(backup)}</span>
            <span className="block truncate text-muted">
              {plural(backup.apps.length, "app")}, {bytes(size)}
              {backup.device && `, from ${backup.device}`}
            </span>
          </span>
        </button>
        <Button kind="quiet" onClick={() => void attempt(api.showInFolder(backup.path))}>
          Show files
        </Button>
        {open ? (
          <Button kind="primary" disabled={picked.size === 0} onClick={() => void attempt(api.restore(serial, backup.path, [...picked]))}>
            Install {plural(picked.size, "app")}
          </Button>
        ) : (
          <Button onClick={() => setOpen(true)}>Restore</Button>
        )}
      </div>
      {open && (
        <ul className="grid grid-cols-2 gap-x-6 px-4 pb-3 pl-11">
          {backup.apps.map((a) => (
            <li key={a.package}>
              <label className={cx("flex items-center gap-3 py-1.5", onTv.has(a.package) && "text-muted")}>
                {onTv.has(a.package) ? (
                  <span className="size-4" />
                ) : (
                  <Checkbox label={`Restore ${a.label}`} checked={picked.has(a.package)} onChange={(on) => toggle(a.package, on)} />
                )}
                <span className="min-w-0 flex-1 truncate" title={a.package}>
                  {a.label}
                </span>
                <span className="shrink-0 tabular-nums text-muted">{onTv.has(a.package) ? "On the TV" : bytes(a.size)}</span>
              </label>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

export function BackupsPage({ serial }: { serial: string }) {
  const backups = useQuery({ queryKey: ["backups"], queryFn: api.backups });
  const settings = useSettings().data;
  const apps = useApps(serial).data ?? [];
  const onTv = new Set(apps.filter((a) => a.installed).map((a) => a.package));
  const own = apps.filter((a) => a.installed && !a.system);

  const choose = async () => {
    const folder = await openDialog({ directory: true, title: "Folder for backups", defaultPath: settings?.backupDir });
    if (folder) await saveSettings({ backupDir: folder });
  };

  return (
    <PageFrame
      title="Backups"
      about="Saves the apps themselves to this computer. Sign-ins and settings inside the apps stay on the TV, because Android does not hand them over."
      actions={
        <>
          <Button onClick={() => useStore.getState().go("apps")}>Choose apps</Button>
          <Button kind="primary" disabled={own.length === 0} onClick={() => void attempt(api.backUp(serial, own.map((a) => a.package)))}>
            Back up {own.length ? plural(own.length, "installed app") : "installed apps"}
          </Button>
        </>
      }
    >
      <div className="mb-4 flex items-center gap-3 text-muted">
        <span className="selectable min-w-0 truncate">{settings?.backupDir}</span>
        <Button kind="quiet" onClick={() => void choose()}>
          Change folder
        </Button>
      </div>
      {backups.isPending ? (
        <Loading what="Reading the backups" />
      ) : backups.isError ? (
        <Failed error={backups.error} retry={() => void backups.refetch()} />
      ) : backups.data.length === 0 ? (
        <Rows>
          <Empty title="No backups yet">Back up your apps before a factory reset, or to move them to another TV.</Empty>
        </Rows>
      ) : (
        <Rows>
          {backups.data.map((b) => (
            <BackupRow key={b.path} serial={serial} backup={b} onTv={onTv} />
          ))}
        </Rows>
      )}
    </PageFrame>
  );
}
