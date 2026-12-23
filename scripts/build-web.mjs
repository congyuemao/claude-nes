import { execFileSync } from "node:child_process";
import { copyFile, mkdir, readFile, stat, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { Script } from "node:vm";

const root = fileURLToPath(new URL("../", import.meta.url));
const target = "wasm32-unknown-unknown";
const cargo = { cwd: root, encoding: "utf8" };
const offline = process.env.CARGO_NET_OFFLINE === "true" ? ["--offline"] : [];
const jobs = process.env.CARGO_BUILD_JOBS ? ["-j", process.env.CARGO_BUILD_JOBS] : [];
execFileSync("cargo", ["build", ...offline, ...jobs, "--profile", "web", "--target", target, "-p", "nes-web"], {
  ...cargo, stdio: "inherit"
});
const metadata = JSON.parse(execFileSync("cargo", ["metadata", ...offline, "--format-version", "1", "--no-deps"], cargo));
const modulePath = path.join(metadata.target_directory, target, "web", "nes_web.wasm");
const source = path.join(root, "web");

// Only local, single-line named imports and exported functions. Wrap each
// module separately so private names stay private in the classic file:// script.
async function bundle() {
  const modules = new Map();
  const output = ['"use strict";', "(() => {", "const modules = Object.create(null);"];
  async function visit(file) {
    if (modules.has(file)) {
      if (!modules.get(file)) throw Error("Circular import: " + file);
      return modules.get(file);
    }
    modules.set(file, null);
    const code = await readFile(path.join(source, "js", file), "utf8");
    const names = new Set();
    const lines = code.split(/\r?\n/);
    for (const [i, line] of lines.entries()) {
      const dep = /^import \{ ([$\w]+(?:, [$\w]+)*) \} from "\.\/([a-z-]+\.js)";$/.exec(line);
      const decl = /^export (?:async )?function ([$\w]+)\(/.exec(line);
      if (dep) {
        const available = await visit(dep[2]);
        for (const name of dep[1].split(", ")) {
          if (!available.has(name)) throw Error(file + ": missing export " + name + " in " + dep[2]);
        }
        lines[i] = 'const { ' + dep[1] + ' } = modules["' + dep[2] + '"];';
      } else if (decl) {
        names.add(decl[1]);
        lines[i] = line.slice(7);
      } else if (/^\s*(import|export)\b/.test(line)) {
        throw Error(file + ":" + (i + 1) + ": unsupported module syntax: " + line);
      }
    }
    const body = lines.join("\n");
    if (/\bimport\s*(?:[.(]|\/[*/])/.test(body)) throw Error(file + ": unsupported import");
    output.push('modules["' + file + '"] = (() => {', body, "return { " + [...names].join(", ") + " };", "})();");
    modules.set(file, names);
    return names;
  }
  await visit("main.js");
  output.push("})();", "");
  const js = output.join("\n");
  new Script(js, { filename: "app.js" });
  return js;
}
const multi = path.join(root, "dist", "web");
const single = path.join(root, "dist", "web-single");
const builtinRom = await readFile(path.join(root, "games", "star-basket", "star-basket.nes"));
const [html, css, js, worklet, wasm] = await Promise.all([
  readFile(path.join(source, "index.html"), "utf8"),
  readFile(path.join(source, "style.css"), "utf8"),
  bundle(),
  readFile(path.join(source, "speaker-worklet.js"), "utf8"),
  readFile(modulePath)
]);
// Script text that can sit inside a <script> element.
const scriptText = text => text.replace(/<\/script/gi, "<\\/script");

function inline(html, tag, content) {
  if (html.split(tag).length !== 2) throw Error("Expected exactly one template tag: " + tag);
  return html.replace(tag, () => content);
}
// The footer names the version this page was built from: a release tag such as
// v0.1.0 links to that release; anything else (v0.1.0-3-gabc1234) to the list.
let version = "dev";
try {
  version = execFileSync("git", ["describe", "--tags", "--always", "--dirty"], cargo).trim() || version;
} catch {}
const releases = "https://github.com/congyuemao/claude-nes/releases";
let page = inline(html, '<a href="' + releases + '" target="_blank" rel="noopener noreferrer" id="version">dev</a>',
  '<a href="' + releases + (/^v\d+\.\d+\.\d+$/.test(version) ? "/tag/" + version : "") +
  '" target="_blank" rel="noopener noreferrer" id="version">' + version + "</a>");
// Both players carry the audio worklet's text, for when speaker-worklet.js
// cannot be loaded by URL (the single-file build, opaque origins).
const appTag = '<script src="app.js" defer></script>';
page = inline(page, appTag,
  '<script type="text/plain" id="speaker-worklet">\n' + scriptText(worklet) + "</script>\n" + appTag);
let bundled = inline(page, '<link rel="stylesheet" href="style.css">', "<style>\n" + css + "\n</style>");
bundled = inline(bundled, appTag, [
  '<script type="application/octet-stream" id="nes-wasm">' + wasm.toString("base64") + "</script>",
  '<script type="application/octet-stream" id="builtin-rom">' + builtinRom.toString("base64") + "</script>",
  "<script>\n" + scriptText(js) + "\n</script>"
].join("\n"));

await Promise.all([mkdir(multi, { recursive: true }), mkdir(single, { recursive: true })]);
const files = ["index.html", "app.js", "style.css", "speaker-worklet.js"];
await Promise.all([
  ...["style.css", "speaker-worklet.js"].map(name => copyFile(path.join(source, name), path.join(multi, name))),
  writeFile(path.join(multi, "app.js"), js),
  writeFile(path.join(multi, "index.html"), page),
  writeFile(path.join(multi, "nes_web.wasm"), wasm),
  writeFile(path.join(multi, "star-basket.nes"), builtinRom),
  writeFile(path.join(single, "index.html"), bundled)
]);
for (const file of [...files, "nes_web.wasm", "star-basket.nes"].map(n => path.join(multi, n)).concat(path.join(single, "index.html"))) {
  console.log(path.relative(root, file), (await stat(file)).size, "bytes");
}
console.log("version", version);
