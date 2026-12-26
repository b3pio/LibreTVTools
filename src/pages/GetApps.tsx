import { CaretRight, CheckCircle, ShieldCheck, WarningCircle } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { api, type AppInfo, type CatalogEntry, type Source } from "../lib/api";
import { bytes, date, withoutScheme } from "../lib/format";
import { ask, attempt, errorText, useApps, useIcons, useStore } from "../lib/state";
import { Button, Loading, Notice, PageFrame, Rows, SearchInput, Section, WebLink, cx } from "../ui";
import { AppIcon } from "./Apps";

function sourceOf(entry: CatalogEntry): { name: string; url: string } {
  const source: Source = entry.source;
  switch (source.kind) {
    case "github":
      return { name: `github.com/${source.repo}`, url: `https://github.com/${source.repo}/releases` };
    case "gitlab":
      return { name: `gitlab.com/${source.project}`, url: `https://gitlab.com/${source.project}/-/releases` };
    case "itch":
      return { name: withoutScheme(source.page), url: source.page };
    case "fdroid":
      return { name: "f-droid.org", url: `https://f-droid.org/packages/${entry.package}/` };
    case "play":
      return { name: "Google Play Store, on the TV", url: `https://play.google.com/store/apps/details?id=${entry.package}` };
    case "url":
      return { name: withoutScheme(source.url).split("/releases/")[0], url: source.url };
  }
}

function Detail({ name, children }: { name: string; children: React.ReactNode }) {
  return (
    <div className="flex gap-4">
      <dt className="w-24 shrink-0 text-muted">{name}</dt>
      <dd className="selectable min-w-0 break-all">{children}</dd>
    </div>
  );
}

function DownloadDetails({ serial, entry }: { serial: string; entry: CatalogEntry }) {
  const found = useQuery({ queryKey: ["download", serial, entry.id], queryFn: () => api.findDownload(serial, entry.id), staleTime: 10 * 60_000 });
  if (found.isPending) return <p className="text-muted">Looking up the file for this TV</p>;
  if (found.isError) return <p className="selectable text-red">{errorText(found.error)}</p>;
  const d = found.data;
  const rights = [...entry.grants, ...entry.access].map((r) => r.replace("android.permission.", ""));
  return (
    <dl className="space-y-1.5">
      {d ? (
        <>
          <Detail name="Download">
            <WebLink href={d.url}>{withoutScheme(d.url)}</WebLink>
          </Detail>
          {d.version && (
            <Detail name="Version">
              {d.version}
              {d.published && `, published ${date(d.published)}`}
            </Detail>
          )}
          {d.size !== null && <Detail name="Size">{bytes(d.size)}</Detail>}
          <Detail name="Checked by">
            {d.sha256 ? (
              <>
                SHA-256 that GitHub publishes for this file: <span className="font-mono text-[13px]">{d.sha256}</span>
              </>
            ) : (
              "The secure connection only. Its publisher gives no checksum."
            )}
          </Detail>
        </>
      ) : (
        <Detail name="Download">Opens the app's Play Store page on the TV. You choose Install there, with the TV's own account.</Detail>
      )}
      <Detail name="Package">{entry.package}</Detail>
      {rights.length > 0 && <Detail name="Also grants">{rights.join(", ")}</Detail>}
      <Detail name="Website">
        <WebLink href={entry.homepage}>{withoutScheme(entry.homepage)}</WebLink>
      </Detail>
    </dl>
  );
}

export function EntryRow({ serial, entry, app, icon }: { serial: string; entry: CatalogEntry; app?: AppInfo; icon?: string }) {
  const [open, setOpen] = useState(false);
  const busy = useStore((s) => s.jobs.some((j) => j.title === `Install ${entry.name}` && (j.state === "running" || j.state === "waiting")));
  // The bridges take the place of the official app, so finding that package says nothing.
  const installed = !!app?.installed && !entry.replaces;
  const source = sourceOf(entry);

  const install = async () => {
    if (entry.replaces && !(await ask({ title: `Install ${entry.name}?`, body: entry.warning ?? "", confirm: "Install", danger: true }))) return;
    void attempt(api.installFromCatalog(serial, entry.id));
  };

  return (
    <div>
      <div className="flex items-center gap-3 px-4 py-3">
        <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="flex min-w-0 flex-1 items-start gap-3 text-left">
          <CaretRight size={14} className={cx("mt-1 shrink-0 text-muted transition-transform", open && "rotate-90")} />
          {installed && <AppIcon data={icon} size={36} />}
          <span className="min-w-0">
            <span className="block font-medium">{entry.name}</span>
            <span className="block leading-5 text-muted">{entry.summary}</span>
            <span className="mt-0.5 block truncate text-[13px] leading-5 text-muted">
              From <WebLink href={source.url}>{source.name}</WebLink>
            </span>
            {entry.warning && (
              <span className="mt-1 flex items-start gap-1.5 text-[13px] leading-5 text-yellow">
                <WarningCircle size={15} weight="fill" className="mt-0.5 shrink-0" />
                {entry.warning}
              </span>
            )}
          </span>
        </button>
        {installed && (
          <span className="flex items-center gap-1.5 whitespace-nowrap text-muted">
            <CheckCircle size={16} weight="fill" className="text-green" />
            {app!.versionName}
          </span>
        )}
        {installed && entry.start && <Button onClick={() => void attempt(api.startService(serial, entry.id))}>Start service</Button>}
        {!(installed && entry.source.kind === "play") && (
          <Button busy={busy} onClick={() => void install()}>
            {installed ? "Install latest" : entry.source.kind === "play" ? "Open on TV" : "Install"}
          </Button>
        )}
      </div>
      {open && (
        <div className="px-4 pb-4 pl-11">
          <DownloadDetails serial={serial} entry={entry} />
        </div>
      )}
    </div>
  );
}

export function GetAppsPage({ serial }: { serial: string }) {
  const catalog = useQuery({ queryKey: ["catalog"], queryFn: api.catalog, staleTime: Infinity });
  const apps = useApps(serial).data;
  const icons = useIcons(serial).data;
  const [search, setSearch] = useState("");

  if (!catalog.data) return <Loading what="Opening the list" />;
  const word = search.trim().toLowerCase();
  const shown = catalog.data.filter((e) => `${e.name} ${e.summary} ${e.category}`.toLowerCase().includes(word));
  const categories = [...new Set(shown.map((e) => e.category))];
  const retired = catalog.data.flatMap((e) => e.retired).filter((r) => apps?.some((a) => a.package === r.package && a.installed));

  return (
    <PageFrame
      title="Get apps"
      about="Every app comes straight from its own developer, F-Droid or the Play Store. Open one to see the exact file and how it is checked."
      bar={<SearchInput aria-label="Search this list" placeholder="Search this list" value={search} onChange={(e) => setSearch(e.target.value)} className="w-72" />}
    >
      {retired.map((r) => (
        <Notice key={r.package} tone="red" action={<Button onClick={() => useStore.getState().go("apps")}>Open Apps</Button>}>
          {r.reason}
        </Notice>
      ))}
      {categories.map((category) => (
        <Section key={category} title={category}>
          <Rows>
            {shown
              .filter((e) => e.category === category)
              .map((e) => (
                <EntryRow key={e.id} serial={serial} entry={e} app={apps?.find((a) => a.package === e.package)} icon={icons?.[e.package]} />
              ))}
          </Rows>
        </Section>
      ))}
      <p className="flex items-center gap-2 text-[13px] text-muted">
        <ShieldCheck size={16} />
        Android also refuses an update that is not signed by the same developer as the app you have.
      </p>
    </PageFrame>
  );
}
