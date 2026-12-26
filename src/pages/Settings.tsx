import { useQuery } from "@tanstack/react-query";
import { open } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import logo from "../../branding/icon.svg";
import LICENCE from "../../LICENSE?raw";
import { api, type Settings, type ToolInfo } from "../lib/api";
import { withoutScheme } from "../lib/format";
import { attempt, lookForUpdate, saveSettings, useSettings, useStore, useVersion } from "../lib/state";
import { Button, Loading, Modal, PageFrame, Row, Rows, Section, Segments, Select, Switch, WebLink } from "../ui";

const LINKS: [string, string, string][] = [
  ["Android TV Guide", "https://www.androidtv-guide.com/", "Compares certified devices"],
  ["r/AndroidTV", "https://www.reddit.com/r/AndroidTV/", "Questions and answers"],
  ["XDA forums", "https://xdaforums.com/c/android-tv.4276/", "Device-specific help"],
  ["iptv-org", "https://github.com/iptv-org/iptv", "Public playlists from around the world"],
  ["Free-TV", "https://github.com/Free-TV/IPTV", "Playlist of free channels"],
  ["Awesome Shizuku", "https://github.com/timschneeb/awesome-shizuku", "Apps that use Shizuku"],
];

function ToolRow({ tool, used }: { tool: ToolInfo; used?: string }) {
  const title = `Download ${tool.name}`;
  const busy = useStore((s) => s.jobs.some((j) => j.title === title && j.state === "running"));
  return (
    <Row
      title={tool.version ? `${tool.name} ${tool.version.replace(/^v/, "")}` : tool.name}
      help={
        <>
          {tool.summary}
          <br />
          From <WebLink href={tool.source}>{withoutScheme(tool.source)}</WebLink>
          {tool.checked ? ", checked against its published SHA-256" : ", over a secure connection"}
          {used && (
            <span className="selectable block">
              In use: {used}
            </span>
          )}
        </>
      }
    >
      <Button kind={tool.tool === "adb" && !used ? "primary" : "plain"} busy={busy} onClick={() => void attempt(api.installTool(tool.tool))}>
        {tool.path ? "Update" : "Download"}
      </Button>
    </Row>
  );
}

export function SettingsPage() {
  const settings = useSettings().data;
  const tools = useQuery({ queryKey: ["tools"], queryFn: api.tools }).data;
  const adb = useQuery({ queryKey: ["adb"], queryFn: api.adbStatus }).data;
  const version = useVersion();
  const [licence, setLicence] = useState(false);
  const [checking, setChecking] = useState(false);
  if (!settings) return <Loading what="Opening settings" />;

  const folder = async (key: "backupDir" | "captureDir", title: string) => {
    const path = await open({ directory: true, title, defaultPath: settings[key] });
    if (path) await saveSettings({ [key]: path });
  };
  const chooseAdb = async () => {
    const path = await open({ title: "Choose adb" });
    if (path) await saveSettings({ adbPath: path });
  };
  const check = async () => {
    setChecking(true);
    await lookForUpdate(true);
    setChecking(false);
  };
  const path = (value: string) => <span className="selectable break-all">{value}</span>;

  return (
    <PageFrame title="Settings">
      <Section title="Appearance">
        <Rows>
          <Row title="Theme">
            <Segments<Settings["theme"]>
              label="Theme"
              value={settings.theme}
              onChange={(theme) => void saveSettings({ theme })}
              options={[
                { value: "dark", label: "Dark" },
                { value: "light", label: "Light" },
                { value: "system", label: "Same as system" },
              ]}
            />
          </Row>
        </Rows>
      </Section>

      <Section title="Installing apps">
        <Rows>
          <Row title="Allow all permissions" help="Apps you install get every permission they ask for, so the TV does not show questions. Only for apps you trust.">
            <Switch label="Allow all permissions" checked={settings.grantPermissions} onChange={(on) => void saveSettings({ grantPermissions: on })} />
          </Row>
          <Row title="Install without the Play Protect check" help="The check is turned off only during an install from here, then put back as it was. Use it when Play Protect blocks an app you trust.">
            <Switch label="Install without the Play Protect check" checked={settings.skipVerifier} onChange={(on) => void saveSettings({ skipVerifier: on })} />
          </Row>
        </Rows>
      </Section>

      <Section title="Folders">
        <Rows>
          <Row title="Backups" help={path(settings.backupDir)}>
            <Button onClick={() => void folder("backupDir", "Folder for backups")}>Change</Button>
          </Row>
          <Row title="Screenshots and recordings" help={path(settings.captureDir)}>
            <Button onClick={() => void folder("captureDir", "Folder for screenshots and recordings")}>Change</Button>
          </Row>
        </Rows>
      </Section>

      <Section title="Mirroring with scrcpy">
        <Rows>
          <Row title="Picture size" help="The longest side. A smaller picture helps when the window stutters.">
            <Select
              label="Picture size"
              className="w-44"
              value={String(settings.mirrorSize)}
              onChange={(v) => void saveSettings({ mirrorSize: Number(v) })}
              options={[
                { value: "0", label: "Same as the TV" },
                { value: "1920", label: "1920 pixels" },
                { value: "1280", label: "1280 pixels" },
                { value: "1024", label: "1024 pixels" },
                { value: "800", label: "800 pixels" },
              ]}
            />
          </Row>
          <Row title="Video quality" help="Lower it for a weak Wi-Fi signal.">
            <Select
              label="Video quality"
              className="w-44"
              value={String(settings.mirrorBitRate)}
              onChange={(v) => void saveSettings({ mirrorBitRate: Number(v) })}
              options={[
                { value: "16", label: "16 Mbps" },
                { value: "0", label: "8 Mbps (normal)" },
                { value: "4", label: "4 Mbps" },
                { value: "2", label: "2 Mbps" },
              ]}
            />
          </Row>
          <Row title="Use Android's own video encoder" help="For a window that stays blank. The app does this by itself when it finds that the TV's video chip gives no picture. The picture is smaller and less smooth.">
            <Switch label="Use Android's own video encoder" checked={settings.mirrorSoftware} onChange={(on) => void saveSettings({ mirrorSoftware: on })} />
          </Row>
          <Row title="Recordings with sound" help="An MKV can still be played if the connection is lost halfway. MP4 works in more video editors.">
            <Segments<Settings["recordFormat"]>
              label="Recordings with sound"
              value={settings.recordFormat}
              onChange={(recordFormat) => void saveSettings({ recordFormat })}
              options={[
                { value: "mkv", label: "MKV" },
                { value: "mp4", label: "MP4" },
              ]}
            />
          </Row>
        </Rows>
      </Section>

      <Section title="Programs on this computer">
        <Rows>
          {tools?.map((t) => <ToolRow key={t.tool} tool={t} used={t.tool === "adb" && adb ? `${adb.path} (${adb.version})` : undefined} />)}
          <Row title="Use another ADB" help={settings.adbPath ? path(settings.adbPath) : "Normally the one above is used, or one that is already on this computer."}>
            {settings.adbPath && <Button onClick={() => void saveSettings({ adbPath: null })}>Stop using it</Button>}
            <Button onClick={() => void chooseAdb()}>Choose file</Button>
          </Row>
        </Rows>
      </Section>

      <Section title="Updates">
        <Rows>
          <Row title="Look for updates when the app starts" help="Asks GitHub whether there is a newer version of Libre TV Tools. Nothing is downloaded until you agree.">
            <Switch label="Look for updates when the app starts" checked={settings.checkUpdates} onChange={(on) => void saveSettings({ checkUpdates: on })} />
          </Row>
          <Row title={`Libre TV Tools ${version ?? ""}`} help={<WebLink href="https://github.com/b3pio/LibreTVTools/releases">All versions</WebLink>}>
            <Button busy={checking} onClick={() => void check()}>
              Check now
            </Button>
          </Row>
        </Rows>
      </Section>

      <Section title="Useful places">
        <Rows>
          {LINKS.map(([name, url, about]) => (
            <Row key={url} title={<WebLink href={url}>{name}</WebLink>} help={about} />
          ))}
        </Rows>
      </Section>

      <Section title="About">
        <div className="flex items-start gap-4">
          <img src={logo} alt="" className="size-14" />
          <div className="max-w-[68ch] leading-5 text-muted">
            <p className="font-medium text-text">Libre TV Tools {version}</p>
            <p className="mt-1">
              Libre TV Tools is a new open source comprehensive tool built with Rust + Tauri for full customisation and tweaks on your Android TV and Google TV devices. Inspired by other older tools like Android TV Tools by bernarbernuli and Flakie's ADB GUI by Paul Jones. It's 100% free and open with no data collection or analytics. The only contact with the internet is to look up or download the things you ask for, and to look for a new version of this app, which you can turn off.
            </p>
            <p className="mb-3 mt-2">
              Copyright © 2026 the Libre TV Tools authors. You can share and change it under the GNU General Public License, version 3. It comes without any warranty.
            </p>
            <Button onClick={() => setLicence(true)}>Read the licence</Button>
          </div>
        </div>
        {licence && (
          <Modal title="GNU General Public License, version 3" wide onClose={() => setLicence(false)}>
            <pre className="selectable m-5 mt-3 overflow-auto whitespace-pre-wrap rounded-md bg-canvas px-3 py-2 font-mono text-xs">{LICENCE}</pre>
          </Modal>
        )}
      </Section>
    </PageFrame>
  );
}
