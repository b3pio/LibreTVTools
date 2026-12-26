import { ArrowClockwise, Moon, Power, Sun } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { api, type PowerAction } from "../lib/api";
import { bytes, date, duration } from "../lib/format";
import { ask, attempt, refreshTv, useStatus } from "../lib/state";
import { Button, Failed, Loading, Menu, PageFrame, Section } from "../ui";

const SCREENS: [string, string][] = [
  ["All settings", "SETTINGS"],
  ["Network", "WIFI_SETTINGS"],
  ["Apps", "MANAGE_APPLICATIONS_SETTINGS"],
  ["Accounts", "SYNC_SETTINGS"],
  ["Storage", "INTERNAL_STORAGE_SETTINGS"],
  ["Sound", "SOUND_SETTINGS"],
  ["Date and time", "DATE_SETTINGS"],
  ["Language", "LOCALE_SETTINGS"],
  ["Keyboard", "INPUT_METHOD_SETTINGS"],
  ["Accessibility", "ACCESSIBILITY_SETTINGS"],
  ["Security", "SECURITY_SETTINGS"],
  ["Usage access", "USAGE_ACCESS_SETTINGS"],
  ["Notification access", "ACTION_NOTIFICATION_LISTENER_SETTINGS"],
  ["System update", "SYSTEM_UPDATE_SETTINGS"],
  ["Developer options", "APPLICATION_DEVELOPMENT_SETTINGS"],
  ["About", "DEVICE_INFO_SETTINGS"],
];

function Meter({ label, used, total }: { label: string; used: number; total: number }) {
  const share = total ? used / total : 0;
  return (
    <div className="flex-1">
      <div className="flex items-baseline justify-between">
        <span className="font-medium">{label}</span>
        <span className="tabular-nums text-muted">
          {bytes(total - used)} free of {bytes(total)}
        </span>
      </div>
      <div className="mt-2 h-2 overflow-hidden rounded-full bg-raised" role="meter" aria-label={`${label} used`} aria-valuenow={Math.round(share * 100)} aria-valuemin={0} aria-valuemax={100}>
        <div className={share > 0.9 ? "h-full bg-red" : "h-full bg-blue"} style={{ width: `${share * 100}%` }} />
      </div>
    </div>
  );
}

export function OverviewPage({ serial }: { serial: string }) {
  const info = useQuery({ queryKey: ["tv", serial, "info"], queryFn: () => api.info(serial) });
  const status = useStatus(serial);

  const power = async (action: PowerAction) => {
    await attempt(api.power(serial, action));
    setTimeout(refreshTv, 800);
  };
  const restart = async (action: PowerAction, title: string, body: string, confirm: string) => {
    if (await ask({ title, body, confirm, danger: action !== "reboot" })) void power(action);
  };

  if (info.isPending) return <Loading what="Reading the TV" />;
  if (info.isError) return <Failed error={info.error} retry={() => void info.refetch()} />;
  const i = info.data;

  const facts: [string, string][] = [
    ["Android", `${i.android} (API ${i.sdk})`],
    ["Security patch", date(`${i.securityPatch}T12:00:00`)],
    ["Build", i.build],
    ["Model", `${i.manufacturer} ${i.model}`],
    ["Code name", i.codename],
    ["Chip", [i.platform, i.cpuCores && `${i.cpuCores} cores`].filter(Boolean).join(", ")],
    ["Runs apps for", i.abis.join(", ")],
    ["Menu resolution", `${i.resolution.replace("x", " × ")} at ${i.density} dpi`],
    ["IP address", i.ip],
    ["MAC address", i.mac],
    ["Serial number", i.serialNumber],
    ["Bootloader", i.bootloader],
    ["Running for", duration(i.uptimeSeconds)],
    ["Private DNS", status.data ? (status.data.privateDns ?? "No server set") : ""],
    ["Play Protect", status.data ? (status.data.playProtect ? "On" : "Off") : ""],
  ];
  const asleep = status.data?.power === "asleep";

  return (
    <PageFrame
      title="Overview"
      actions={
        <>
          <Button icon={asleep ? Sun : Moon} onClick={() => void power(asleep ? "wake" : "sleep")}>
            {asleep ? "Wake up" : "Standby"}
          </Button>
          <Button
            icon={ArrowClockwise}
            onClick={() => void restart("reboot", "Restart the TV?", "It comes back in a minute or two. You may have to connect again.", "Restart")}
          >
            Restart
          </Button>
          <Menu
            label="More power options"
            items={[
              {
                label: "Turn off",
                icon: Power,
                run: () => void restart("off", "Turn the TV off?", "This is a full shutdown. You can only turn it on again with its own button or remote.", "Turn off"),
              },
              {
                label: "Restart to recovery",
                run: () => void restart("recovery", "Restart to recovery?", "Recovery is a repair menu. Most remotes do not work there, so have a USB keyboard ready.", "Restart to recovery"),
              },
              {
                label: "Restart to bootloader",
                run: () => void restart("bootloader", "Restart to the bootloader?", "The screen may stay black. Unplug the power to leave it.", "Restart to bootloader"),
              },
            ]}
          />
        </>
      }
    >
      <div className="mb-7 flex gap-8 rounded-lg bg-panel px-4 py-4">
        <Meter label="Storage" used={i.storageTotal - i.storageAvailable} total={i.storageTotal} />
        <Meter label="Memory" used={i.memoryTotal - i.memoryAvailable} total={i.memoryTotal} />
      </div>

      <Section title="Details">
        <dl className="grid grid-cols-[minmax(0,1fr)_minmax(0,1fr)] gap-x-8 rounded-lg bg-panel px-4 py-2 max-[1250px]:grid-cols-1">
          {facts
            .filter(([, value]) => value)
            .map(([name, value]) => (
              <div key={name} className="flex justify-between gap-4 py-1.5">
                <dt className="shrink-0 text-muted">{name}</dt>
                <dd className="selectable truncate text-right" title={value}>
                  {value}
                </dd>
              </div>
            ))}
        </dl>
      </Section>

      <Section title="Open on the TV">
        <div className="flex flex-wrap gap-2">
          {SCREENS.map(([label, screen]) => (
            <Button key={screen} onClick={() => void attempt(api.openTvSettings(serial, screen))}>
              {label}
            </Button>
          ))}
        </div>
      </Section>
    </PageFrame>
  );
}
