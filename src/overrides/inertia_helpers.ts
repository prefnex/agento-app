/**
 * Stands in for `@adonisjs/inertia/helpers`: finds a page among the site's,
 * and the few the app adds under `app/`.
 */
type Load = () => Promise<{ default: unknown }>;

const PREFIX = "./pages/";
const OWN: Record<string, Load> = {
  "app/opening.tsx": async () => ({
    default: (await import("@/screens/opening")).Opening,
  }),
  "app/opening_chat.tsx": async () => ({
    default: (await import("@/screens/opening")).OpeningChat,
  }),
};

export function resolvePageComponent(
  path: string,
  pages: Record<string, Load>
): Promise<{ default: unknown }> {
  const load = OWN[path.slice(PREFIX.length)] ?? pages[path];
  if (!load) {
    throw new Error(`Page not found: "${path}"`);
  }
  return load();
}
