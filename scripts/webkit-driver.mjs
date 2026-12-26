// Starts the app on Linux and drives it with WebKitWebDriver (package webkit2gtk-driver on Debian and Ubuntu).
// Usage: TVTOOLS_APP=/usr/bin/libre-tv-tools TVTOOLS_CONFIG_DIR=<empty folder> node webkit-driver.mjs <script.mjs>
import { spawn } from "node:child_process";
import { runScript } from "./driver.mjs";

const PORT = process.env.WEBDRIVER_PORT || 4461;
const KEYS = { Escape: "\uE00C", Enter: "\uE007", Tab: "\uE004" };

async function connect() {
  const server = spawn(process.env.WEBDRIVER || "WebKitWebDriver", [`--port=${PORT}`], {
    stdio: "inherit",
    // Without this the app does not let itself be driven.
    env: { ...process.env, TAURI_WEBVIEW_AUTOMATION: "true" },
  });
  const call = async (method, path, body) => {
    const reply = await fetch(`http://127.0.0.1:${PORT}${path}`, { method, body: body && JSON.stringify(body) });
    const { value } = await reply.json();
    if (value?.error) throw new Error(`${value.error}: ${value.message}`);
    return value;
  };
  for (let i = 0; ; i++) {
    try {
      await call("GET", "/status");
      break;
    } catch (error) {
      if (i > 40) throw error;
      await new Promise((r) => setTimeout(r, 250));
    }
  }
  const { sessionId } = await call("POST", "/session", {
    capabilities: { alwaysMatch: { "webkitgtk:browserOptions": { binary: process.env.TVTOOLS_APP || "/usr/bin/libre-tv-tools", args: [] } } },
  });
  const session = `/session/${sessionId}`;
  await call("POST", `${session}/timeouts`, { script: 300000 });
  const actions = (...list) => call("POST", `${session}/actions`, { actions: list });
  const typeKeys = (keys) =>
    actions({ type: "key", id: "keyboard", actions: keys.flatMap((value) => [{ type: "keyDown", value }, { type: "keyUp", value }]) });
  return {
    async close() {
      await call("DELETE", session).catch(() => {});
      server.kill();
    },
    async eval(expression) {
      const script = `const done = arguments[arguments.length - 1];
        (async () => (${expression}))().then((value) => done({ value }), (error) => done({ error: String(error?.stack || error) }));`;
      const result = await call("POST", `${session}/execute/async`, { script, args: [] });
      if (result.error) throw new Error(result.error);
      return result.value ?? undefined;
    },
    pressAt: (x, y, button) =>
      actions({
        type: "pointer",
        id: "mouse",
        parameters: { pointerType: "mouse" },
        actions: [
          { type: "pointerMove", duration: 0, x: Math.round(x), y: Math.round(y) },
          { type: "pointerDown", button: button === "right" ? 2 : 0 },
          { type: "pointerUp", button: button === "right" ? 2 : 0 },
        ],
      }),
    key: (key) => typeKeys([KEYS[key] ?? key]),
    type: (text) => typeKeys([...text]),
    capture: () => call("GET", `${session}/screenshot`),
  };
}

await runScript(connect);
