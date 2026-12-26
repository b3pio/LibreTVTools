// Refreshes the app descriptions taken from Universal Android Debloater.
// Usage: node scripts/update-uad.mjs [a local uad_lists.json]
import { readFileSync, writeFileSync } from "node:fs";

const SOURCE = "https://raw.githubusercontent.com/Universal-Debloater-Alliance/universal-android-debloater-next-generation/main/resources/assets/uad_lists.json";
const TARGET = new URL("../src-tauri/crates/tvcore/assets/uad-packages.json", import.meta.url);
const GROUPS = { Recommended: "safe", Advanced: "optional", Expert: "keep", Unsafe: "keep" };

const [local] = process.argv.slice(2);
const list = JSON.parse(local ? readFileSync(local, "utf8") : await (await fetch(SOURCE)).text());

/** Links cannot be opened from the list, and a line that only introduces one says nothing without it. */
function clean(line) {
  const bare = line.replace(/https?:\/\/[^\s)\]]+/g, "\0");
  if (!bare.includes("\0")) return line.replace(/\s+/g, " ").trim();
  if (/^[^\0]{0,40}\0[\s.)]*$/.test(bare) && /^\W*(pithus|source|see|more|info|link|cf|analysis|\0)/i.test(bare)) return "";
  return bare
    .replace(/[([]\s*\0\s*[)\]]/g, "")
    .replace(/\s*[:=-]?\s*\0/g, "")
    .replace(/\s+/g, " ")
    .trim();
}

const groups = { safe: [], optional: [], keep: [] };
for (const [name, { removal, description }] of Object.entries(list)) {
  const text = (description ?? "").split("\n").map((line) => clean(line).replace(/\s*:$/, "")).filter((line) => /[a-z]/i.test(line)).join("\n");
  if (text) groups[GROUPS[removal]].push(`${JSON.stringify(name)}: ${JSON.stringify(text)}`);
}
const body = Object.entries(groups).map(([group, lines]) => `"${group}": {\n${lines.sort().join(",\n")}\n}`);
writeFileSync(TARGET, `{\n${body.join(",\n")}\n}\n`);
console.log(Object.entries(groups).map(([group, lines]) => `${group} ${lines.length}`).join(", "));
