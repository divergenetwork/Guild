// Development: send every change to the frontend's source into a running
// development Guild, whose page rebuilds and reloads by itself.
//
//     GUILD_DEV_TOOL='{"template":"<tool template id>","owner":"template"}' node scripts/push.mjs
//
// Every file under src/ is sent once as it starts, then each one as it is
// saved, with `diverge run tools upload`. The `diverge` CLI must be on the
// PATH, signed in as an account allowed to upload into the tool. Add
// `GUILD_DEV_CIVILIZATION=<name>` to use a civilization other than the CLI's default.
import { spawn } from "node:child_process";
import { readdirSync, statSync, watch } from "node:fs";
import { join, relative, sep } from "node:path";

const tool = process.env.GUILD_DEV_TOOL;
if (!tool) {
  console.error("Set GUILD_DEV_TOOL to the development Guild, as the CLI names a tool: {\"template\":\"<id>\",\"owner\":\"template\"}");
  process.exit(2);
}
const root = new URL("..", import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1");
const source = join(root, "src");

function send(file) {
  const parts = ["frontend", ...relative(root, file).split(sep)];
  const body = JSON.stringify({ kind: "file", tool: JSON.parse(tool), path: parts });
  const args = ["run", ...(process.env.GUILD_DEV_CIVILIZATION ? ["--civilization", process.env.GUILD_DEV_CIVILIZATION] : []), "tools", "upload", "--path", file, body];
  const started = Date.now();
  const child = spawn("diverge", args, { stdio: ["ignore", "pipe", "pipe"] });
  let said = "";
  child.stdout.on("data", (chunk) => (said += chunk));
  child.stderr.on("data", (chunk) => (said += chunk));
  child.on("close", (code) => {
    const line = said.trim().split("\n").pop();
    console.log(`${code === 0 ? "sent" : "FAILED"} ${parts.slice(1).join("/")} (${Date.now() - started} ms)${code === 0 ? "" : `: ${line}`}`);
  });
}

function every(folder) {
  for (const name of readdirSync(folder)) {
    const path = join(folder, name);
    if (statSync(path).isDirectory()) every(path);
    else send(path);
  }
}

every(source);
const pending = new Map();
watch(source, { recursive: true }, (_, name) => {
  if (!name) return;
  const file = join(source, name);
  clearTimeout(pending.get(file));
  // Editors save in bursts: one send for each burst.
  pending.set(file, setTimeout(() => {
    pending.delete(file);
    try {
      if (statSync(file).isFile()) send(file);
    } catch {
      // Removed: nothing to send.
    }
  }, 150));
});
console.log(`watching ${source}`);
