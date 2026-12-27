// Uses the real window to work on a connected emulator, and checks each result on the device itself.
// Usage: TVTOOLS_ADB=<adb> TVTOOLS_SERIAL=<serial> SHOTS=<folder> node scripts/cdp-driver.mjs scripts/smoke.mjs (webkit-driver.mjs on Linux)
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const serial = process.env.TVTOOLS_SERIAL;
const shots = process.env.SHOTS;
if (!serial) throw new Error("TVTOOLS_SERIAL is missing");

const adb = (script) => {
  const run = () => execFileSync(process.env.TVTOOLS_ADB, ["-s", serial, "shell", script], { encoding: "utf8" }).trim();
  try {
    return run();
  } catch (error) {
    if (!/not found|offline|closed/.test(error.stderr)) throw error;
    execFileSync(process.env.TVTOOLS_ADB, ["-s", serial, "wait-for-device"], { timeout: 60000 });
    return run();
  }
};
if (adb("getprop ro.boot.qemu") !== "1") throw new Error("smoke tests only run on an emulator");
const installed = (pkg) => adb("pm list packages").split(/\r?\n/).includes(`package:${pkg}`);

let failures = 0;
function check(name, ok, detail = "") {
  console.log(`${ok ? "ok  " : "FAIL"} ${name}${ok ? "" : ` ${detail}`}`);
  if (!ok) failures++;
}

export default async (d) => {
  const go = async (page) => {
    await d.eval(`window.__tv.useStore.getState().go("${page}")`);
    await d.waitFor("!!document.querySelector('h1') && !document.querySelector('main .animate-spin')", 30000, page);
  };
  const jobEnd = async (title) => {
    const last = `window.__tv.useStore.getState().jobs.findLast((j) => j.title === ${JSON.stringify(title)})`;
    await d.waitFor(`["done", "failed", "cancelled"].includes(${last}?.state)`, 180000, `${title} to end`);
    return d.eval(last);
  };
  const button = (text, within = "document") =>
    d.eval(`(() => { const b = [...${within}.querySelectorAll("button")].filter((b) => b.textContent.trim() === ${JSON.stringify(text)} && !b.disabled).pop(); if (!b) return false; b.click(); return true; })()`);
  const choose = async (label, option) => {
    await d.mouse(`[aria-label=${JSON.stringify(label)}]`);
    await d.waitFor("!!document.querySelector('[role=option]')", 5000, `${label} list`);
    await d.sleep(250);
    await d.mouse(option, { byText: true, tag: "[role=option]" });
  };
  const tryRow = (title, text) =>
    d.eval(`(() => {
      const name = [...document.querySelectorAll("main *")].find((e) => e.children.length === 0 && e.textContent === ${JSON.stringify(title)});
      for (let row = name; row; row = row.parentElement) {
        const b = [...row.querySelectorAll("button")].find((b) => b.textContent.trim() === ${JSON.stringify(text)} && !b.disabled);
        if (b) { b.click(); return true; }
        if (row.parentElement?.classList.contains("divide-y")) return false;
      }
      return false;
    })()`);
  const rowButton = async (title, text) => {
    for (let i = 0; i < 40; i++) {
      if (await tryRow(title, text)) return;
      await d.sleep(500);
    }
    throw new Error(`no ${text} button for ${title}`);
  };

  await d.waitFor("!!(window.__tv && document.querySelector('h1'))");
  await d.eval("window.__tv.api.clearJobs().then(() => window.__tv.useStore.setState({ jobs: [] }))");

  // An earlier run that stopped half-way leaves this behind.
  adb("pm enable com.google.android.tvlauncher");
  for (const pkg of ["me.efesser.flauncher", "com.leanbitlab.ltvL", "com.leanbitlab.l2tvlauncher", "com.omeda.arc", "com.klevico.monet", "com.overdevs.at4k", "ps.salsa.tvlauncher"]) if (installed(pkg)) adb(`pm uninstall ${pkg}`);
  await d.eval("window.__tv.queryClient.invalidateQueries()");

  await go("devices");
  await d.eval(`window.__tv.api.connect(${JSON.stringify(serial)}).then((s) => window.__tv.useStore.getState().select(s))`);

  await go("overview");
  adb("input keyevent KEYCODE_HOME");
  check("a settings button opens that screen", await button("About"));
  await d.sleep(2500);
  check("...on the TV", adb("dumpsys activity activities | grep ResumedActivity").includes("settings"));
  await d.mouse('[role="application"]');
  await d.key("Escape");
  await d.key("Escape");
  await d.sleep(2500);
  check("Escape on the picture goes back on the TV", !adb("dumpsys activity activities | grep ResumedActivity").includes("tv.settings"));

  await go("home");
  await d.waitFor("document.querySelector('main').innerText.includes('LTvLauncher')", 15000, "home screens to install");
  for (const [name, pkg] of Object.entries({ LTvLauncher: "com.leanbitlab.ltvL", L2TvLauncher: "com.leanbitlab.l2tvlauncher", "Arc Launcher": "com.omeda.arc", "Monet Launcher": "com.klevico.monet", "AT4K Launcher": "com.overdevs.at4k", "Salsa TV": "ps.salsa.tvlauncher" })) {
    await rowButton(name, "Install");
    const job = await jobEnd(`Install ${name}`);
    check(`${name} installs from the Home screen page`, job.state === "done" && installed(pkg), JSON.stringify(job));
    if (process.env.TRY_HOMES) {
      adb(`cmd package set-home-activity ${pkg}`);
      const can = adb("cmd package query-activities --brief -a android.intent.action.MAIN -c android.intent.category.HOME");
      check("...and is a home screen", can.includes(`${pkg}/`), can);
    }
    adb(`pm uninstall ${pkg}`);
  }

  await go("getApps");
  await rowButton("FLauncher", "Install");
  await d.sleep(1500);
  await d.screenshot(`${shots}/job.png`);
  const install = await jobEnd("Install FLauncher");
  check("FLauncher installs from the list", install.state === "done" && installed("me.efesser.flauncher"), JSON.stringify(install));

  await go("home");
  await rowButton("FLauncher", "Use");
  await d.waitFor("!!document.querySelector('[role=dialog]')", 15000, "question about the maker's home screen");
  await d.screenshot(`${shots}/home-question.png`);
  await button("Switch it off");
  await d.sleep(6000);
  const before = adb("cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.HOME");
  check("home screen changes", before.includes("flauncher"), before);
  await d.screenshot(`${shots}/home-changed.png`);
  await go("apps");
  const refused = await d.eval(`window.__tv.api.appAction(${JSON.stringify(serial)}, "me.efesser.flauncher", "uninstall").then(() => "", String)`);
  check("the home screen in use cannot be uninstalled", refused.includes("home screen"), refused);
  await go("home");
  await d.sleep(1000);
  await rowButton("It is switched off", "Switch on");
  await d.sleep(6000);
  const after = adb("cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.HOME");
  check("the maker's home screen comes back", after.includes("tvlauncher"), after);
  await d.waitFor("[...document.querySelectorAll('main button')].some((b) => b.textContent === 'Switch off' && !b.disabled)", 15000, "Switch off");
  await d.screenshot(`${shots}/home-default.png`);
  await rowButton("It is on", "Switch off");
  await d.waitFor("!!document.querySelector('[role=dialog]')", 5000, "switch off question");
  await button("Switch it off");
  await d.waitFor("document.querySelector('main').innerText.includes('It is switched off')", 30000, "default home off");
  check("the default home screen can be switched off directly", adb("pm list packages -d").includes("com.google.android.tvlauncher"));
  await rowButton("It is switched off", "Switch on");
  await d.waitFor("document.querySelector('main').innerText.includes('It is on')", 30000, "default home on");
  check("...and on again", !adb("pm list packages -d").includes("com.google.android.tvlauncher"));

  await go("tweaks");
  await choose("Animation speed", "Twice as fast");
  await d.sleep(3000);
  check("a tweak reaches the TV", adb("settings get global window_animation_scale") === "0.5");
  await choose("Animation speed", "Normal");
  await d.sleep(2000);
  await choose("Screen density", "240");
  await d.waitFor("document.body.innerText.includes('Is the TV still readable?')", 15000, "trial dialog");
  check("density changes", adb("wm density").includes("Override density: 240"));
  await d.screenshot(`${shots}/trial.png`);
  await d.sleep(17000);
  check("density goes back without an answer", !adb("wm density").includes("Override"), adb("wm density"));
  check("the question is gone", !(await d.eval("document.body.innerText.includes('Is the TV still readable?')")));
  await choose("Screen density", "280");
  await d.waitFor("document.body.innerText.includes('Is the TV still readable?')", 15000, "trial dialog");
  await button("Keep it");
  await d.sleep(17000);
  check("density stays when kept", adb("wm density").includes("Override density: 280"));
  await choose("Screen density", "TV's default");
  await d.waitFor("document.body.innerText.includes('Is the TV still readable?')", 15000, "trial dialog");
  await button("Keep it");
  await d.sleep(1000);
  const earc = "io.github.nbrideau.earcvolume";
  if (installed(earc)) adb(`pm uninstall ${earc}`);
  await d.eval("window.__tv.queryClient.invalidateQueries()");
  await rowButton("eARC Volume", "Install");
  const sound = await jobEnd("Install eARC Volume");
  check("eARC Volume installs from the Tweaks page", sound.state === "done" && installed(earc), JSON.stringify(sound));
  check("...and may show its volume bar", adb(`appops get ${earc} SYSTEM_ALERT_WINDOW`).includes("allow"));
  adb(`pm uninstall ${earc}`);

  await go("files");
  adb("rm -rf /sdcard/SmokeTest");
  await button("New folder");
  await d.waitFor("!!document.querySelector('[role=dialog] input')", 5000, "name dialog");
  await d.eval("document.querySelector('[role=dialog] input').focus()");
  await d.type("SmokeTest");
  await button("Create");
  await d.sleep(1500);
  check("a folder is created", adb("ls /sdcard").includes("SmokeTest"));
  await d.waitFor("!!document.querySelector('main [title=SmokeTest]')", 10000, "the new folder in the list");
  await d.eval("document.querySelector('main [title=SmokeTest]').closest('button').click()");
  await d.waitFor("document.querySelector('main').innerText.includes('This folder is empty')", 10000, "the folder to open");
  await d.sleep(1500);
  await d.screenshot(`${shots}/folder.png`);
  await d.eval(`window.__tv.api.saveScreenshot(${JSON.stringify(serial)}).then((p) => window.__tv.api.push(${JSON.stringify(serial)}, [p], "/sdcard/SmokeTest"))`);
  await jobEnd("Copy 1 item to the TV");
  const picture1 = adb("ls /sdcard/SmokeTest");
  const tv = JSON.stringify(serial);
  await d.eval(`window.__tv.api.transfer(${tv}, ["/sdcard/SmokeTest/${picture1}"], "/sdcard/Download", true)`);
  await jobEnd("Copy 1 item on the TV");
  check("a file is copied on the TV", adb("ls /sdcard/Download").includes(picture1));
  await d.eval(`window.__tv.api.transfer(${tv}, ["/sdcard/SmokeTest/${picture1}"], "/sdcard/Download", false)`);
  const clash = await jobEnd("Move 1 item on the TV");
  check("...and never over another file", clash.state === "failed" && adb("ls /sdcard/SmokeTest").includes(picture1), JSON.stringify(clash));
  const opened = await d.eval(`window.__tv.api.openFile(${tv}, "/sdcard/Download/${picture1}").then(() => "opened", String)`);
  console.log("     open a picture on the TV:", opened);
  adb(`rm '/sdcard/Download/${picture1}'`);
  await d.eval(`window.__tv.api.deleteFiles(${tv}, ["/sdcard/SmokeTest"])`);

  await go("apps");
  await d.eval(`[...document.querySelectorAll("main button")].find((b) => b.textContent.includes("me.efesser.flauncher"))?.click()`);
  await d.waitFor("!!document.querySelector('[role=dialog]')", 5000, "app dialog");
  await d.sleep(1500);
  await d.screenshot(`${shots}/app-dialog.png`);
  await button("Back up");
  const backup = await jobEnd("Back up 1 app");
  check("an app is backed up", backup.state === "done" && existsSync(backup.path), JSON.stringify(backup));
  await d.eval(`window.__tv.api.appAction(${JSON.stringify(serial)}, "me.efesser.flauncher", "uninstall")`);
  check("an app is uninstalled", !installed("me.efesser.flauncher"));
  await d.eval("window.__tv.queryClient.invalidateQueries()");
  await go("backups");
  await d.sleep(1500);
  await button("Restore");
  await d.sleep(500);
  await d.screenshot(`${shots}/backup-open.png`);
  await button("Install 1 app");
  const restore = await jobEnd("Restore 1 app");
  check("the backup is restored", restore.state === "done" && installed("me.efesser.flauncher"), JSON.stringify(restore));
  await d.eval(`window.__tv.api.appAction(${JSON.stringify(serial)}, "me.efesser.flauncher", "uninstall")`);

  // Android only accepts a right that the app asks for, so any app that asks will do.
  const tested = new Set();
  for (const app of await d.eval(`window.__tv.api.apps(${JSON.stringify(serial)})`)) {
    if (!app.installed || app.system) continue;
    const call = (name, ...args) => d.eval(`window.__tv.api.${name}(${[serial, app.package, ...args].map((a) => JSON.stringify(a)).join(", ")}).then((r) => r ?? "", String)`);
    for (const { id, permission, allowed } of await call("access")) {
      if (tested.has(id) || (permission && !app.permissions.includes(permission))) continue;
      tested.add(id);
      const problem = (await call("setAccess", id, !allowed)) || (await call("setAccess", id, allowed));
      check(`special access ${id} on ${app.package}`, !problem, problem);
    }
  }

  await go("debloat");
  const pkg = await d.eval(`window.__tv.api.apps(${tv}).then((all) => all.find((a) => a.installed && a.enabled && a.advice?.verdict === "safe").package)`);
  const pick = () => d.eval(`[...document.querySelectorAll("main li")].find((li) => li.textContent.includes(${JSON.stringify(pkg)}))?.querySelector("input").click()`);
  const isOff = () => adb("pm list packages -d").split(/\r?\n/).includes(`package:${pkg}`);
  await pick();
  await d.screenshot(`${shots}/debloat-picked.png`);
  await button("Turn off");
  await d.waitFor("!!document.querySelector('[role=dialog]')", 5000, "turn off question");
  await button("Turn off", "document.querySelector('[role=dialog]')");
  const off = await jobEnd("Turn off 1 app");
  check(`${pkg} is turned off from the Debloat page`, off.state === "done" && isOff(), JSON.stringify(off));
  await d.mouse("Off", { byText: true, tag: "[role=radio]" });
  await d.waitFor(`document.querySelector("main ul")?.innerText.includes(${JSON.stringify(pkg)})`, 30000, "the app under Off");
  await pick();
  await button("Turn on");
  const back = await jobEnd("Turn on 1 app");
  check("...and on again", back.state === "done" && !isOff(), JSON.stringify(back));
  await d.mouse("Leave on", { byText: true, tag: "[role=radio]" });
  check("apps the TV needs cannot be selected", await d.eval("document.querySelectorAll('main li').length > 5 && !document.querySelector('main li input')"));

  await go("getApps");
  if (installed("com.m3u.smartphone")) adb("pm uninstall com.m3u.smartphone");
  await d.eval("window.__tv.queryClient.invalidateQueries()");
  await d.sleep(3000);
  await rowButton("M3UAndroid", "Install");
  await d.waitFor("window.__tv.useStore.getState().jobs.some((j) => j.state === 'waiting' || (j.title === 'Install M3UAndroid' && j.state === 'done'))", 90000, "Play Protect notice");
  if (await d.eval("window.__tv.useStore.getState().jobs.some((j) => j.state === 'waiting')")) {
    await d.sleep(3500);
    await d.screenshot(`${shots}/play-protect.png`);
    check("a Play Protect question is noticed", true);
    adb("input keyevent KEYCODE_DPAD_DOWN; input keyevent KEYCODE_DPAD_DOWN; input keyevent KEYCODE_DPAD_CENTER");
    const blocked = await jobEnd("Install M3UAndroid");
    check("...and the block is explained", blocked.state === "failed" && blocked.message.includes("Play Protect blocked"), JSON.stringify(blocked));
  } else console.log("skip Play Protect did not ask this time");

  const setSettings = (change) => d.eval(`window.__tv.api.settings().then((s) => window.__tv.api.saveSettings({ ...s, ...${JSON.stringify(change)} })).then(() => window.__tv.queryClient.invalidateQueries({ queryKey: ["settings"] }))`);
  const started = (title, line) =>
    d.waitFor(`window.__tv.useStore.getState().jobs.findLast((j) => j.title === ${JSON.stringify(title)})?.log.some((l) => l.startsWith(${JSON.stringify(line)}))`, 120000, line);
  for (const mirrorSoftware of [false, true]) {
    await d.eval("window.__tv.api.clearJobs().then(() => window.__tv.useStore.setState({ jobs: [] }))");
    await setSettings({ mirrorSoftware });
    await d.eval(`window.__tv.api.record(${JSON.stringify(serial)})`);
    await started("Record the screen", "Recording");
    await d.sleep(4000);
    await button("Stop and save");
    const video = await jobEnd("Record the screen");
    check(`a recording is saved${mirrorSoftware ? " with Android's own encoder" : ""}`, video.state === "done" && readFileSync(video.path).includes("moov"), JSON.stringify(video));
  }
  const encoder = (await d.eval("window.__tv.api.settings()")).devices.find((v) => v.serial === serial)?.encoder;
  check("the emulator's video encoder is known to work", encoder?.works === true, JSON.stringify(encoder));
  const picture = await d.eval(`window.__tv.api.saveScreenshot(${JSON.stringify(serial)})`);
  check("a screenshot is saved", readFileSync(picture).subarray(1, 4).toString() === "PNG");

  await go("advanced");
  await d.eval("document.querySelector('[aria-label=Command]').focus()");
  await d.type("adb shell echo 'one  two' $((2+3))");
  await button("Run");
  await d.sleep(1500);
  check("a command runs", await d.eval("document.querySelector('main').innerText.includes('one  two 5')"));
  await d.eval("document.querySelector('[aria-label=Command]').focus()");
  const local = join(tmpdir(), "two words.txt").replaceAll("\\", "/");
  writeFileSync(local, "smoke");
  await d.type(`adb push "${local}" "/sdcard/two words.txt"`);
  await button("Run");
  await d.sleep(2500);
  check("an adb command runs, with quoted paths", adb("ls /sdcard").includes("two words.txt"));
  adb("rm '/sdcard/two words.txt'");
  await d.screenshot(`${shots}/advanced-used.png`);

  await button("Start");
  await d.waitFor("document.querySelectorAll('main .text-red.break-all').length > 0", 15000, "log lines");
  check("the log is shown", true);
  await d.screenshot(`${shots}/log.png`);
  const logFile = await d.eval(`window.__tv.api.saveLog(${JSON.stringify(serial)}, "all", null)`);
  check("the log is saved", readFileSync(logFile, "utf8").split("\n").length > 100);
  await button("Pause");

  const volume = (await d.eval(`window.__tv.api.media(${JSON.stringify(serial)})`)).volume;
  const wanted = volume.level === 5 ? 6 : 5;
  await d.eval(`window.__tv.api.setVolume(${JSON.stringify(serial)}, ${wanted})`);
  check("the volume is set", adb("cmd media_session volume --stream 3 --get").includes(`volume is ${wanted} `));
  await d.eval(`window.__tv.api.setVolume(${JSON.stringify(serial)}, ${volume.level})`);

  await go("settings");
  await choose("Picture size", "1024 pixels");
  await d.mouse("MP4", { byText: true, tag: "[role=radio]" });
  await d.sleep(500);
  const saved = await d.eval("window.__tv.api.settings()");
  check("mirroring options are saved", saved.mirrorSize === 1024 && saved.recordFormat === "mp4", JSON.stringify(saved));
  await d.eval(`window.__tv.api.mirror(${JSON.stringify(serial)}, true)`);
  await started("Mirror and record the TV", "Recording");
  await d.sleep(12000);
  await button("Close window");
  const mirror = await jobEnd("Mirror and record the TV");
  await setSettings({ mirrorSize: 0, recordFormat: "mkv", mirrorSoftware: false });
  check("closing a mirror window keeps a playable MP4", mirror.state === "done" && mirror.path.endsWith(".mp4") && readFileSync(mirror.path).includes("moov"), JSON.stringify(mirror));

  const found = await d.eval("window.__tv.api.findUpdate().then((u) => u ?? 'none', String)");
  console.log("     newer version:", JSON.stringify(found));
  check("GitHub answers which version is the newest", found === "none" || !!found.version, JSON.stringify(found));
  await d.eval("window.__tv.useStore.setState({ update: { version: '99.0.0', notes: 'Something new.', page: 'https://github.com/b3pio/LibreTVTools/releases', size: 9000000, password: false } })");
  await button("Update to 99.0.0");
  await d.waitFor("document.querySelector('[role=dialog]')?.innerText.includes('99.0.0 is available')", 5000, "update dialog");
  await d.sleep(500);
  await d.screenshot(`${shots}/update.png`);
  await button("Later");
  await d.sleep(500);
  check("an update can wait", (await d.eval("window.__tv.api.settings()")).laterUpdate === "99.0.0" && !(await d.eval("!!document.querySelector('[role=dialog]')")));
  await setSettings({ laterUpdate: null });

  console.log(failures ? `${failures} FAILED` : "all passed");
  if (failures) process.exitCode = 1;
};
