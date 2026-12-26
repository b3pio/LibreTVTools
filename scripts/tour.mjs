// Opens every page against a connected emulator and saves a picture of each.
// Usage: TVTOOLS_SERIAL=emulator-5580 SHOTS=<folder> node scripts/cdp-driver.mjs scripts/tour.mjs (webkit-driver.mjs on Linux)
const serial = process.env.TVTOOLS_SERIAL;
const shots = process.env.SHOTS;

export default async (d) => {
  await d.waitFor("!!(window.__tv && document.querySelector('h1'))");
  await d.eval(`window.__tv.useStore.getState().select(null), window.__tv.useStore.getState().go("devices")`);
  await d.waitFor(`document.body.innerText.includes(${JSON.stringify(serial)})`);
  await d.screenshot(`${shots}/devices.png`);
  await d.eval(`window.__tv.api.connect(${JSON.stringify(serial)}).then((s) => window.__tv.useStore.getState().select(s))`);
  for (const page of ["overview", "apps", "debloat", "getApps", "backups", "files", "home", "tweaks", "advanced", "settings"]) {
    await d.eval(`window.__tv.useStore.getState().go("${page}")`);
    await d.waitFor("!!document.querySelector('h1') && !document.querySelector('main .animate-spin')", 30000, page);
    await d.sleep(1200);
    await d.screenshot(`${shots}/${page}.png`);
    const wide = await d.eval("document.querySelector('main').scrollWidth > document.querySelector('main').clientWidth");
    console.log(page, wide ? "OVERFLOWS" : "ok");
  }
};