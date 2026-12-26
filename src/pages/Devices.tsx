import { Usb, WifiHigh } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { open } from "@tauri-apps/plugin-dialog";
import { useState, type FormEvent } from "react";
import { toast } from "sonner";
import { api, type Found, type KnownDevice } from "../lib/api";
import { date, plural } from "../lib/format";
import { ask, attempt, queryClient, useDevices, useStore } from "../lib/state";
import { Button, Empty, Input, Menu, Notice, PageFrame, Row, Rows, Section, WebLink, cx, type MenuItem } from "../ui";

const STATE: Record<string, { text: string; color: string }> = {
  device: { text: "Connected", color: "bg-green" },
  unauthorized: { text: "Waiting for you to allow this computer on the TV", color: "bg-yellow" },
  "no permissions": { text: "Linux does not let you use it yet", color: "bg-yellow" },
  offline: { text: "Not answering", color: "bg-red" },
  away: { text: "Not connected", color: "bg-muted" },
};

const LINK = {
  usb: { text: "USB", icon: Usb },
  network: { text: "Network", icon: WifiHigh },
  emulator: { text: "Emulator", icon: null },
};

const refreshDevices = () => queryClient.invalidateQueries({ queryKey: ["devices"] });

function useConnect() {
  const [busy, setBusy] = useState<string | null>(null);
  const connect = async (address: string) => {
    setBusy(address);
    const serial = await attempt(api.connect(address));
    await refreshDevices();
    setBusy(null);
    if (serial) {
      useStore.getState().select(serial);
      useStore.getState().go("overview");
    }
    return serial;
  };
  return { busy, connect };
}

function DeviceRow({ device, busy, connect }: { device: KnownDevice; busy: boolean; connect: (address: string) => void }) {
  const selected = useStore((s) => s.serial === device.serial);
  const state = STATE[device.state] ?? { text: device.state, color: "bg-muted" };
  const link = LINK[device.link];
  const [moving, setMoving] = useState(false);
  const moveToNetwork = async () => {
    setMoving(true);
    const serial = await attempt(api.moveToNetwork(device.serial));
    await refreshDevices();
    setMoving(false);
    if (serial) {
      useStore.getState().select(serial);
      toast.success(`Connected over the network as ${serial}. You can unplug the cable.`);
    }
  };
  const items: MenuItem[] = [];
  if (device.saved) {
    items.push({
      label: "Rename",
      run: async () => {
        const name = await ask({ title: "Rename this TV", body: "", confirm: "Rename", input: { label: "Name", value: device.name } });
        if (name) await attempt(api.renameDevice(device.serial, name)).then(refreshDevices);
      },
    });
  }
  if (device.state !== "away" && device.link === "network") {
    items.push({
      label: "Disconnect",
      run: async () => {
        await attempt(api.disconnect(device.serial));
        if (selected) useStore.getState().select(null);
        await refreshDevices();
      },
    });
  }
  if (device.saved) {
    items.push({
      label: "Remove from list",
      danger: true,
      run: () => void attempt(api.forgetDevice(device.serial)).then(refreshDevices),
    });
  }
  return (
    <Row
      title={device.name || device.serial}
      help={
        <span className="flex items-center gap-2">
          <span className={cx("size-2 shrink-0 rounded-full", state.color)} />
          {device.state === "away" && device.link === "usb" ? "Not plugged in" : state.text}
          <span className="flex items-center gap-1">
            {link.icon && <link.icon size={15} />}
            {link.text}
          </span>
          <span className="selectable">{device.serial}</span>
          {device.state === "away" && device.lastUsed > 0 && <span>last used {date(device.lastUsed)}</span>}
        </span>
      }
    >
      {device.link === "usb" && device.state === "device" && (
        <Button icon={WifiHigh} busy={moving} title="Connects this device over your network, so the cable is no longer needed" onClick={() => void moveToNetwork()}>
          Go wireless
        </Button>
      )}
      <Button kind={selected && device.state === "device" ? "plain" : "primary"} busy={busy} disabled={device.link === "usb" && device.state === "away"} onClick={() => connect(device.serial)}>
        {device.state !== "device" ? "Connect" : selected ? "Open" : "Use this TV"}
      </Button>
      {items.length > 0 && <Menu label={`More for ${device.name || device.serial}`} items={items} />}
    </Row>
  );
}

function Pairing() {
  const [address, setAddress] = useState("");
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const pair = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    const done = await attempt(api.pair(address, code).then(() => true));
    setBusy(false);
    if (done) {
      setCode("");
      toast.success("Paired. Now connect with the other address, the one on the main Wireless debugging screen.");
    }
  };
  return (
    <form onSubmit={pair} className="mt-3 flex gap-2">
      <Input aria-label="Pairing address" placeholder="Pairing address, 192.168.1.20:37123" value={address} onChange={(e) => setAddress(e.target.value)} className="w-72" />
      <Input aria-label="Pairing code" placeholder="6-digit code" inputMode="numeric" maxLength={6} value={code} onChange={(e) => setCode(e.target.value)} className="w-28" />
      <Button type="submit" busy={busy} disabled={!address || code.length !== 6}>
        Pair
      </Button>
    </form>
  );
}

/** The rule of packaging/linux/70-libre-tv-tools.rules, for the one download that cannot install it. */
const UDEV = `echo 'SUBSYSTEM=="usb", ENV{DEVTYPE}=="usb_device", ENV{ID_USB_INTERFACES}=="*:ff4201:*", TAG+="uaccess"' | sudo tee /etc/udev/rules.d/70-libre-tv-tools.rules`;

const HELP = [
  {
    title: "Turn on debugging on the TV",
    text: "Open Settings, then System (or Device Preferences), then About. Press OK seven times on Build (or Android TV OS build). Go back one step, open Developer options, and turn on USB debugging. Some devices call it Network debugging or ADB debugging.",
  },
  {
    title: "Find the TV's IP address",
    text: "Open Settings, then Network & Internet, and select the connected network. The address looks like 192.168.1.20. The TV and this computer have to be on the same network.",
  },
  {
    title: "The TV asks to allow USB debugging",
    text: "That message appears the first time. Tick Always allow from this computer, choose Allow, then press Connect here again. If it does not appear, turn USB debugging off and on.",
  },
];

export function DevicesPage() {
  const devices = useDevices();
  const adb = useQuery({ queryKey: ["adb"], queryFn: api.adbStatus });
  const { busy, connect } = useConnect();
  const [address, setAddress] = useState("");
  const [found, setFound] = useState<Found[] | null>(null);
  const [scanning, setScanning] = useState(false);

  const scan = async () => {
    setScanning(true);
    const list = await attempt(api.scan());
    setScanning(false);
    if (list) setFound(list);
  };

  const importOld = async () => {
    const folder = await open({ directory: true, title: "Folder of Android TV Tools 4" });
    if (!folder) return;
    const result = await attempt(api.importOldTool(folder));
    if (result) {
      toast.success(`Imported ${plural(result.devices, "TV")} and ${plural(result.backups, "backup")}.`);
      await queryClient.invalidateQueries();
    }
  };

  const unknown = found?.filter((f) => !devices.data?.some((d) => d.serial === f.address && d.state === "device"));

  return (
    <PageFrame title="TVs" about="Android TV, Google TV and Fire TV devices, over your network or a USB cable.">
      {adb.data === null && (
        <Notice
          action={
            <Button kind="primary" onClick={() => void attempt(api.installTool("adb"))}>
              Download ADB
            </Button>
          }
        >
          ADB is needed to talk to the TV. It comes straight from Google, dl.google.com, and is about 8 MB.
        </Notice>
      )}

      <form
        className="mb-7 flex gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          void connect(address).then((ok) => ok && setAddress(""));
        }}
      >
        <Input aria-label="IP address of the TV" placeholder="IP address, 192.168.1.20" value={address} onChange={(e) => setAddress(e.target.value)} className="w-64" />
        <Button type="submit" kind="primary" busy={busy === address && !!address} disabled={!address.trim() || !adb.data}>
          Connect
        </Button>
        <Button busy={scanning} disabled={!adb.data} onClick={() => void scan()}>
          Find TVs on my network
        </Button>
      </form>

      {unknown && (
        <Section title="Found on your network" aside={<Button kind="quiet" onClick={() => setFound(null)}>Hide</Button>}>
          {unknown.length === 0 ? (
            <p className="leading-5 text-muted">Nothing new. Devices only show up when they are on and debugging is turned on.</p>
          ) : (
            <Rows>
              {unknown.map((f) => (
                <Row key={f.address} title={<span className="selectable">{f.address}</span>} help={f.wirelessDebugging ? "Uses wireless debugging, so pair it first" : "Accepts ADB connections"}>
                  <Button kind="primary" busy={busy === f.address} onClick={() => void connect(f.address)}>
                    Connect
                  </Button>
                </Row>
              ))}
            </Rows>
          )}
        </Section>
      )}

      <Section title="Your TVs">
        {devices.data && devices.data.length > 0 ? (
          <Rows>
            {devices.data.map((d) => (
              <DeviceRow key={d.serial} device={d} busy={busy === d.serial} connect={(a) => void connect(a)} />
            ))}
          </Rows>
        ) : (
          <Rows>
            <Empty title="No TVs yet">Type the TV's IP address above, search the network, or plug it in with a USB cable.</Empty>
          </Rows>
        )}
      </Section>

      <Section title="First time">
        <Rows>
          {HELP.map((h) => (
            <details key={h.title} className="group px-4 py-3">
              <summary className="font-medium">{h.title}</summary>
              <p className="mt-2 max-w-[68ch] leading-5 text-muted">{h.text}</p>
            </details>
          ))}
          <details className="px-4 py-3">
            <summary className="font-medium">Connect with a USB cable</summary>
            <div className="mt-2 max-w-[68ch] space-y-2 leading-5 text-muted">
              <p>
                Turn on debugging first, then plug the device into this computer. It shows up under Your TVs by itself. On a streaming stick, use the port it gets power from. On a TV or box, look for a port marked USB debugging or OTG; its other USB ports are only for drives. The cable has to carry data, and many charging cables do not.
              </p>
              <p>
                Go wireless then connects the same device over your network, without typing an address. Most devices forget that when they restart, so plug the cable in and press it once more.
              </p>
              <p>
                If nothing shows up on Windows, install <WebLink href="https://developer.android.com/studio/run/win-usb">Google's USB driver</WebLink>.
              </p>
              <p>
                Linux only lets you use the device after a udev rule allows it. The deb, rpm and pacman packages install that rule. With the AppImage, run this once in a terminal, plug the device in again and press Connect:
              </p>
              <pre className="whitespace-pre-wrap break-all rounded-md bg-canvas px-3 py-2 font-mono text-[13px]">{UDEV}</pre>
            </div>
          </details>
          <details className="px-4 py-3">
            <summary className="font-medium">Reach a TV in another home</summary>
            <p className="mt-2 max-w-[68ch] leading-5 text-muted">
              Put the TV and this computer on the same private network with a VPN app such as Tailscale or WireGuard, and connect to the address the TV has there. The address of a tunnel such as ngrok works too, but then anyone on the internet can knock on the TV's debugging port, so close the tunnel afterwards. Never forward port 5555 on a router.
            </p>
          </details>
          <details className="px-4 py-3">
            <summary className="font-medium">Pair with a code (Android 11 and later)</summary>
            <p className="mt-2 max-w-[68ch] leading-5 text-muted">
              On the TV, open Developer options, then Wireless debugging, then Pair device with pairing code. Copy what it shows. This is only needed once per computer.
            </p>
            <Pairing />
          </details>
          <Row title="Coming from Android TV Tools 4?" help="Choose its folder to take over your device history and app backups. Nothing in it is changed.">
            <Button onClick={() => void importOld()}>Choose folder</Button>
          </Row>
        </Rows>
      </Section>
    </PageFrame>
  );
}
