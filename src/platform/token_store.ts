import { invoke, isTauri } from "@tauri-apps/api/core";

interface TokenStore {
  read: (instance: string) => Promise<string | null>;
  remove: (instance: string) => Promise<void>;
  write: (instance: string, token: string) => Promise<void>;
}

/** The system's own password store, through the commands in `src-tauri`. */
const keychain: TokenStore = {
  read: (instance) => invoke("read_token", { instance }),
  write: (instance, token) => invoke("write_token", { instance, token }),
  remove: (instance) => invoke("remove_token", { instance }),
};

/** For `pnpm dev` in a browser only: there is no password store there. */
const tab: TokenStore = {
  read: async (instance) => sessionStorage.getItem(`token ${instance}`),
  write: async (instance, token) =>
    sessionStorage.setItem(`token ${instance}`, token),
  remove: async (instance) => sessionStorage.removeItem(`token ${instance}`),
};

export const tokenStore: TokenStore = isTauri() ? keychain : tab;
