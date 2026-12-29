import type { components, paths } from "./api_types";

export type Schema<Name extends keyof components["schemas"]> =
  components["schemas"][Name];

/** The `data` a `GET` of this path answers with. */
export type Answer<Path extends keyof paths> = paths[Path] extends {
  get: {
    responses: {
      200: { content: { "application/json": { data: infer Data } } };
    };
  };
}
  ? Data
  : never;
