export type Params = Record<string, string>;

const PARAM = /:(\w+)(?:\(([^)]*)\))?/g;

/**
 * Turns `/tasks/:id/pause` into a matcher that returns `{ id }`.
 * `/settings/:section(account|security)` accepts those two only.
 */
function compile(pattern: string): (path: string) => Params | null {
  const source = pattern.replace(
    PARAM,
    (_, name: string, choices = "[^/]+") => `(?<${name}>${choices})`
  );
  const expression = new RegExp(`^${source}/?$`);
  return (path) => {
    const match = expression.exec(path);
    if (!match) {
      return null;
    }
    return Object.fromEntries(
      Object.entries(match.groups ?? {}).map(([name, value]) => [
        name,
        decodeURIComponent(value),
      ])
    );
  };
}

/** The first route that matches wins, so fixed paths go before `:id`. */
export function createMatcher<T extends { pattern: string }>(routes: T[]) {
  const compiled = routes.map((route) => ({
    route,
    match: compile(route.pattern),
  }));
  return (path: string): { route: T; params: Params } | null => {
    for (const { route, match } of compiled) {
      const params = match(path);
      if (params) {
        return { route, params };
      }
    }
    return null;
  };
}

/** Fills `/tasks/{id}/pause` with the values of `{ id }`. */
export function fillPath(template: string, params: Params): string {
  return template.replace(/\{(\w+)\}/g, (_, name: string) =>
    encodeURIComponent(params[name] ?? "")
  );
}
