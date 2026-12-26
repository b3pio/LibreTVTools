import { CheckCircle } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { toast } from "sonner";
import { api, type HomeApp } from "../lib/api";
import { ask, attempt, refreshTv, useApps, useIcons } from "../lib/state";
import { Button, Failed, Loading, PageFrame, Row, Rows, Section } from "../ui";
import { AppIcon } from "./Apps";
import { EntryRow } from "./GetApps";

export function HomePage({ serial }: { serial: string }) {
  const homes = useQuery({ queryKey: ["tv", serial, "homes"], queryFn: () => api.homes(serial) });
  const catalog = useQuery({ queryKey: ["catalog"], queryFn: api.catalog, staleTime: Infinity }).data;
  const apps = useApps(serial).data;
  const icons = useIcons(serial).data;
  const [busy, setBusy] = useState<string | null>(null);
  if (homes.isPending) return <Loading what="Looking for home screens" />;
  if (homes.isError) return <Failed error={homes.error} retry={() => void homes.refetch()} />;
  const { current, available, stock, disabledStock } = homes.data;
  const other = current && !current.stock ? current : available.find((h) => !h.stock);
  const more = catalog?.filter((e) => e.category === "Home screens" && !apps?.some((a) => a.package === e.package && a.installed)) ?? [];
  const name = (pkg: string) => apps?.find((a) => a.package === pkg)?.label ?? pkg;

  const bringBack = async () => {
    setBusy("stock");
    await attempt(api.restoreHome(serial), "The default home screen is back");
    await refreshTv();
    setBusy(null);
  };
  const use = async (home: HomeApp) => {
    setBusy(home.component);
    let changed = await attempt(api.setHome(serial, home.component, false));
    if (changed === false) {
      const yes = await ask({
        title: "Switch off the default home screen?",
        body: `This TV gives its own home screen priority, so ${name(home.package)} only opens when that one is off. If ${name(home.package)} then does not work, it is switched on again by itself. You can also bring it back on this page.`,
        confirm: "Switch it off",
      });
      if (yes) changed = await attempt(api.setHome(serial, home.component, true));
    }
    if (changed) toast.success(`${name(home.package)} is now the home screen`);
    await refreshTv();
    setBusy(null);
  };

  const switchOff = async (next: HomeApp) => {
    const yes = await ask({
      title: "Switch off the default home screen?",
      body: `The Home button then opens ${name(next.package)}. If that does not work, the default one is switched on again by itself.\n\nOn some Google TV devices, the YouTube or Netflix button on the remote stops working while it is off.`,
      confirm: "Switch it off",
    });
    if (!yes) return;
    setBusy("stock");
    await attempt(api.setHome(serial, next.component, true), "The default home screen is off");
    await refreshTv();
    setBusy(null);
  };
  const commands = stock.length > 0 ? stock.map((p) => `adb shell pm disable-user --user 0 ${p}`) : disabledStock.map((p) => `adb shell pm enable ${p}`);

  return (
    <PageFrame title="Home screen" about="Choose which app opens when you press Home.">
      <Section title="On this TV">
        <Rows>
          {available.map((h) => (
            <div key={h.component} className="flex items-center gap-3 px-4 py-3">
              <AppIcon data={icons?.[h.package]} />
              <div className="min-w-0 flex-1">
                <div className="font-medium">{name(h.package)}</div>
                <div className="truncate text-muted">{h.stock ? "Built in" : h.package}</div>
              </div>
              {current?.component === h.component ? (
                <span className="flex items-center gap-1.5 text-muted">
                  <CheckCircle size={16} weight="fill" className="text-green" />
                  In use
                </span>
              ) : (
                <Button busy={busy === h.component} onClick={() => void use(h)}>
                  Use
                </Button>
              )}
            </div>
          ))}
        </Rows>
      </Section>
      {commands.length > 0 && (
        <Section title="Default home screen">
          <Rows>
            <Row
              title={stock.length > 0 ? "It is on" : "It is switched off"}
              help={
                stock.length === 0
                  ? current
                    ? "Switching it on also makes it the home screen again."
                    : "This TV has no home screen at all now, so the Home button does nothing. Switch this one on."
                  : other
                    ? `Switch it off when it keeps coming back or uses too much memory. ${name(other.package)} then opens instead.`
                    : "It can only be switched off when there is another home screen. Install one below first."
              }
              below={
                <details className="mt-2">
                  <summary className="text-[13px] text-muted">Show the commands</summary>
                  <pre className="mt-2 whitespace-pre-wrap break-all font-mono text-[13px] leading-5 text-muted">{commands.join("\n")}</pre>
                </details>
              }
            >
              {stock.length > 0 ? (
                <Button busy={busy === "stock"} disabled={!other} onClick={() => other && void switchOff(other)}>
                  Switch off
                </Button>
              ) : (
                <Button busy={busy === "stock"} onClick={() => void bringBack()}>
                  Switch on
                </Button>
              )}
            </Row>
          </Rows>
        </Section>
      )}
      {more.length > 0 && (
        <Section title="Get another one">
          <Rows>
            {more.map((e) => (
              <EntryRow key={e.id} serial={serial} entry={e} />
            ))}
          </Rows>
        </Section>
      )}
    </PageFrame>
  );
}
