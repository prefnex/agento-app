/**
 * Copies the site's screens from a checkout of the core into `src/site/`,
 * byte for byte, so the app always looks like the site.
 *
 *   node scripts/sync_site.mjs --core ../core
 *
 * `src/site/` is generated: change a screen in the core, then run this.
 */
import { execFileSync } from "node:child_process";
import {
  cp,
  mkdir,
  mkdtemp,
  readdir,
  readFile,
  rm,
  writeFile,
} from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { parseArgs } from "node:util";

const TARGET = path.resolve(import.meta.dirname, "../src/site");

const { values } = parseArgs({ options: { core: { type: "string" } } });
if (!values.core) {
  console.error("Usage: node scripts/sync_site.mjs --core <path to the core>");
  process.exit(1);
}
const core = path.resolve(values.core);

/** Screens that belong to the browser only: the admin panel and the landing page. */
const SITE_ONLY = [
  "inertia/pages/admin",
  "inertia/components/admin",
  "inertia/pages/home.tsx",
  "inertia/pages/auth/authorize_app.tsx",
  "inertia/pages/auth/reset_password.tsx",
  "inertia/components/landing",
  "inertia/layouts/admin.tsx",
  "inertia/layouts/public.tsx",
  "inertia/lib/passkey.ts",
  "inertia/lib/screen_control.ts",
  "inertia/lib/voice_ticket.ts",
];

const COPIES = [
  ["inertia/app.tsx", "inertia/app.tsx"],
  ["inertia/client.ts", "inertia/client.ts"],
  ["inertia/types.ts", "inertia/types.ts"],
  ...["assets", "components", "css", "hooks", "layouts", "lib", "pages"].map(
    (name) => [`inertia/${name}`, `inertia/${name}`]
  ),
  ["app/theme", "theme"],
  ["resources/lang", "lang"],
  [".adonisjs/client/registry/index.ts", "registry.ts"],
  ["docs/api/openapi.yaml", "openapi.yaml"],
];

const LANG_FOR_SERVER = /\/(?:admin|home|emails|validator)\.json$/;

function isWanted(source) {
  const relative = path.relative(core, source).split(path.sep).join("/");
  return !(
    SITE_ONLY.some(
      (skipped) => relative === skipped || relative.startsWith(`${skipped}/`)
    ) || LANG_FOR_SERVER.test(`/${relative}`)
  );
}

const fresh = await mkdtemp(path.join(tmpdir(), "agento-site-"));
for (const [from, to] of COPIES) {
  await cp(path.join(core, from), path.join(fresh, to), {
    recursive: true,
    filter: isWanted,
  });
}

// The theme helper that reads an HTTP request is of no use here.
await rm(path.join(fresh, "theme/request_theme.ts"), { force: true });

const git = (...args) =>
  execFileSync("git", ["-C", core, ...args], { encoding: "utf8" }).trim();
const version = {
  commit: git("rev-parse", "HEAD"),
  dirty:
    git("status", "--porcelain", "--", ...COPIES.map(([from]) => from)) !== "",
};
await writeFile(
  path.join(fresh, "VERSION.json"),
  `${JSON.stringify(version, null, 2)}\n`
);

/** The files under a folder, as paths inside it. */
async function filesIn(folder) {
  const entries = await readdir(folder, {
    recursive: true,
    withFileTypes: true,
  });
  return entries
    .filter((entry) => entry.isFile())
    .map((entry) =>
      path.relative(folder, path.join(entry.parentPath, entry.name))
    );
}

// Only what changed is written, and nothing disappears on the way: a running
// `tauri dev` that reads a file while it is missing stays on that error.
await mkdir(TARGET, { recursive: true });
const wanted = await filesIn(fresh);
for (const file of wanted) {
  const target = path.join(TARGET, file);
  const content = await readFile(path.join(fresh, file));
  const current = await readFile(target).catch(() => null);
  if (!current?.equals(content)) {
    await mkdir(path.dirname(target), { recursive: true });
    await writeFile(target, content);
  }
}
for (const file of await filesIn(TARGET)) {
  if (!wanted.includes(file)) {
    await rm(path.join(TARGET, file));
  }
}
await rm(fresh, { recursive: true, force: true });

const { name } = JSON.parse(
  await readFile(path.join(core, "package.json"), "utf8")
);
console.log(`Copied the screens of ${name} at ${version.commit.slice(0, 7)}.`);
