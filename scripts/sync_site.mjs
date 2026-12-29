/**
 * Copies the site's screens from a checkout of the core into `src/site/`,
 * byte for byte, so the app always looks like the site.
 *
 *   node scripts/sync_site.mjs --core ../core
 *
 * `src/site/` is generated: change a screen in the core, then run this.
 */
import { execFileSync } from "node:child_process";
import { cp, mkdir, readFile, rm, writeFile } from "node:fs/promises";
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
  "inertia/pages/home.tsx",
  "inertia/pages/auth/authorize_app.tsx",
  "inertia/pages/auth/reset_password.tsx",
  "inertia/components/landing",
  "inertia/layouts/admin.tsx",
  "inertia/layouts/public.tsx",
  "inertia/lib/passkey.ts",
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

await rm(TARGET, { recursive: true, force: true });
await mkdir(TARGET, { recursive: true });
for (const [from, to] of COPIES) {
  await cp(path.join(core, from), path.join(TARGET, to), {
    recursive: true,
    filter: isWanted,
  });
}

// The theme helper that reads an HTTP request is of no use here.
await rm(path.join(TARGET, "theme/request_theme.ts"), { force: true });

const git = (...args) =>
  execFileSync("git", ["-C", core, ...args], { encoding: "utf8" }).trim();
const version = {
  commit: git("rev-parse", "HEAD"),
  dirty:
    git("status", "--porcelain", "--", ...COPIES.map(([from]) => from)) !== "",
};
await writeFile(
  path.join(TARGET, "VERSION.json"),
  `${JSON.stringify(version, null, 2)}\n`
);

const { name } = JSON.parse(
  await readFile(path.join(core, "package.json"), "utf8")
);
console.log(`Copied the screens of ${name} at ${version.commit.slice(0, 7)}.`);
