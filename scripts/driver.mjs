// What the test scripts can do with the running app, on top of a browser connection:
// { eval, pressAt, key, type, capture, close }. See cdp-driver.mjs (Windows) and webkit-driver.mjs (Linux).
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { pathToFileURL } from "node:url";

function makeDriver(browser) {
  const d = {
    ...browser,
    async click(selector) {
      const ok = await d.eval(`(() => { const el = document.querySelector(${JSON.stringify(selector)}); if (!el) return false; el.click(); return true; })()`);
      if (!ok) throw new Error("no element: " + selector);
    },
    async clickText(text, tag = "button") {
      const ok = await d.eval(`(() => { const els = [...document.querySelectorAll(${JSON.stringify(tag)})]; const el = els.find(e => e.textContent.trim().startsWith(${JSON.stringify(text)})); if (!el) return false; el.click(); return true; })()`);
      if (!ok) throw new Error("no element with text: " + text);
    },
    /** Real mouse events at an element's centre (base-ui menus listen to pointer events). */
    async mouse(selectorOrText, { button = "left", byText = false, contains = false, exact = false, tag = "*" } = {}) {
      const t = JSON.stringify(selectorOrText);
      const test = exact ? `e.textContent.trim() === ${t}` : contains ? `e.textContent.includes(${t})` : `e.textContent.trim().startsWith(${t})`;
      const box = await d.eval(`(() => {
        const el = ${byText ? `[...document.querySelectorAll(${JSON.stringify(tag)})].filter(e => ${test}).pop()` : `document.querySelector(${JSON.stringify(selectorOrText)})`};
        if (!el) return null; el.scrollIntoView({block: "center"}); const r = el.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
      })()`);
      if (!box) throw new Error("no element: " + selectorOrText);
      await browser.pressAt(box.x, box.y, button);
    },
    async waitFor(expression, timeoutMs = 30000, label = expression) {
      const t0 = Date.now();
      while (Date.now() - t0 < timeoutMs) {
        if (await d.eval(expression)) return;
        await d.sleep(150);
      }
      throw new Error("timeout waiting for: " + label);
    },
    sleep: (ms) => new Promise((r) => setTimeout(r, ms)),
    async screenshot(path) {
      const data = await browser.capture();
      mkdirSync(dirname(path), { recursive: true });
      writeFileSync(path, Buffer.from(data, "base64"));
      return path;
    },
  };
  return d;
}

/** Runs the script named on the command line. It default-exports async (d) => {...}. */
export async function runScript(connect) {
  const script = process.argv[2];
  if (!script) throw new Error("give the script to run");
  const { default: run } = await import(pathToFileURL(resolve(script)).href);
  const d = makeDriver(await connect());
  try {
    await run(d);
  } finally {
    await d.close();
  }
}
