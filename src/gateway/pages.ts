import { startConnection } from "@/platform/browser_flows";
import { ApiError, request } from "./api";
import type { paths } from "./api_types";
import type { Answer, Schema } from "./contract";
import { createMatcher, type Params } from "./routes";
import { session } from "./session";
import { instance, me } from "./shared";

/** Read only when the visit asks for it, as with Inertia's partial reloads. */
type Prop = () => unknown;

export interface Page {
  component: string;
  /** Language files whose texts this page uses. */
  messages: string[];
  props?: Record<string, Prop>;
  url?: string;
}

export interface Redirect {
  flash?: Flash;
  to: string;
}

export interface Flash {
  error?: string;
  success?: string;
}

interface Visit {
  params: Params;
  query: URLSearchParams;
}

interface PageRoute {
  /** `guest` pages are for signed-out people only, `any` for everyone. */
  for?: "guest" | "any";
  load: (visit: Visit) => Page | Redirect | Promise<Page | Redirect>;
  /** Its answer is a page of another site, opened in the browser. */
  opensBrowser?: true;
  pattern: string;
}

/** Several props of a page often come from one answer: ask once. */
function once<T>(read: () => Promise<T>): () => Promise<T> {
  let answer: Promise<T> | null = null;
  return () => {
    answer ??= read();
    return answer;
  };
}

function reader<Path extends keyof paths>(
  path: Path,
  query?: Record<string, string | null>
) {
  return once(() => request<Answer<Path>>("GET", path, { query }));
}

function props<T extends object>(
  read: () => Promise<T>,
  names: (keyof T & string)[]
): Record<string, Prop> {
  return Object.fromEntries(
    names.map((name) => [name, async () => (await read())[name]])
  );
}

const SIDEBAR = [
  "upcomingReminders",
  "recentActivity",
  "pendingApprovalsCount",
  "memorySummary",
  "assistantDocuments",
  "welcome",
] as const;

/** FGT-05: what is forgotten with each memory, by its id. */
function derivedById({ derived }: Schema<"MemoryScreen">) {
  return Object.fromEntries(
    derived.map(({ memoryId, memories }) => [memoryId, memories])
  );
}

/** PRV-08: the open conversation, with the list and the side panel beside it. */
function chatPage(
  component: string,
  id: string | null,
  query = new URLSearchParams()
): Page {
  const before = {
    beforeCreatedAt: query.get("beforeCreatedAt"),
    beforeId: query.get("beforeId"),
  };
  const conversation = once(() =>
    request<Answer<"/conversations/{id}/messages">>(
      "GET",
      `/conversations/${id}/messages`,
      { query: before }
    )
  );
  const history = async () => {
    const { messages, nextCursor } = await conversation();
    return { messages, nextCursor };
  };
  return {
    component,
    messages: ["conversations"],
    // Without the cursor of older messages: a reload must read the newest ones.
    url: component === "chats/show" ? `/chats/${id}` : undefined,
    props: {
      chats: () => request("GET", "/conversations"),
      conversation: async () =>
        id ? (await conversation()).conversation : null,
      canSend: async () => (id ? (await conversation()).canSend : false),
      // No button where the system's web view has no microphone to give.
      voiceAvailable: async () =>
        id !== null &&
        "mediaDevices" in navigator &&
        Boolean((await conversation()).voiceAvailable),
      history: async () => (id ? history() : null),
      olderHistory: async () => (before.beforeId ? history() : null),
      ...props(reader("/conversations/sidebar"), [...SIDEBAR]),
    },
  };
}

/** The API sends a service's name in the user's language; the screen has its own texts. */
function withNameKeys<T extends { scopeNote?: string | null }>(
  connector: string,
  item: T
) {
  const texts = `connections.connectors.${connector}`;
  return {
    ...item,
    displayNameKey: `${texts}.name`,
    scopeNoteKey: item.scopeNote ? `${texts}.scopeNote` : null,
  };
}

const TASK_TABS = ["reminders", "goals", "waiting", "done"];
const SETTINGS_SECTIONS =
  "account|security|assistant|appearance|approvals|secrets|channels|privacy";

const legal = async () => {
  const { minimumAge, requireTerms, termsUrl, privacyUrl } =
    await instance.get();
  return { minimumAge, requireTerms, termsUrl, privacyUrl };
};

const PAGES: PageRoute[] = [
  // Signing in and what an account must finish first
  {
    pattern: "/login",
    for: "guest",
    load: () => ({
      component: "auth/login",
      messages: ["auth"],
      props: props(instance.get.bind(instance), [
        "registrationOpen",
        "mailConfigured",
      ]),
    }),
  },
  {
    pattern: "/login/2fa",
    for: "guest",
    load: () =>
      session.challenge
        ? { component: "auth/two_factor", messages: ["auth"] }
        : { to: "/login" },
  },
  {
    pattern: "/signup",
    for: "guest",
    load: async () =>
      (await instance.get()).registrationOpen
        ? { component: "auth/signup", messages: ["auth"], props: { legal } }
        : { to: "/login" },
  },
  {
    pattern: "/forgot-password",
    for: "guest",
    load: () => ({ component: "auth/forgot_password", messages: ["auth"] }),
  },
  {
    pattern: "/verify-email",
    for: "any",
    load: async () => {
      if (session.token && (await me.get()).user.emailVerified) {
        return { to: "/chats" };
      }
      return {
        component: "auth/verify_email",
        messages: ["auth"],
        props: { isAuthenticated: () => Boolean(session.token) },
      };
    },
  },
  {
    pattern: "/terms/accept",
    load: async () => {
      const { required, ...terms } = await request<Answer<"/terms">>(
        "GET",
        "/terms"
      );
      return required
        ? {
            component: "auth/accept_terms",
            messages: ["auth"],
            props: { legal: () => terms },
          }
        : { to: "/chats" };
    },
  },
  {
    pattern: "/account/closed",
    load: async () => {
      const { closure } = await me.get();
      return closure
        ? {
            component: "account/closed",
            messages: ["account"],
            props: {
              closedAt: () => closure.closedAt,
              purgeAfter: () => closure.purgeAfter,
            },
          }
        : { to: "/chats" };
    },
  },

  // Chats
  { pattern: "/", load: () => ({ to: "/chats" }) },
  { pattern: "/dashboard", load: () => ({ to: "/chats" }) },
  {
    pattern: "/chats",
    load: async () => {
      const chats = await request<Schema<"ConversationSummary">[]>(
        "GET",
        "/conversations"
      );
      const first = chats.find(({ kind }) => kind === "main") ?? chats[0];
      const page = chatPage("chats/index", first?.id ?? null);
      return { ...page, props: { ...page.props, chats: () => chats } };
    },
  },
  {
    pattern: "/chats/:id",
    load: ({ params, query }) => chatPage("chats/show", params.id, query),
  },

  // Work
  {
    pattern: "/tasks",
    load: ({ query }) => {
      const tab = query.get("tab") ?? "";
      const schedule = reader("/schedule");
      return {
        component: "tasks/index",
        messages: ["schedule", "tasks"],
        props: {
          ...props(reader("/tasks"), ["tasks", "goals", "categories"]),
          ...props(schedule, ["reminders"]),
          initialTab: () => (TASK_TABS.includes(tab) ? tab : "running"),
        },
      };
    },
  },
  {
    pattern: "/tasks/ideas",
    load: () => ({
      component: "tasks/ideas",
      messages: ["tasks"],
      props: { ideas: reader("/ideas") },
    }),
  },
  {
    pattern: "/schedule",
    load: () => ({
      component: "schedule/index",
      messages: ["schedule"],
      props: props(reader("/schedule"), ["reminders", "monitors", "digest"]),
    }),
  },
  {
    pattern: "/feed",
    load: () => ({
      component: "feed/index",
      messages: ["feed"],
      props: props(reader("/feed"), [
        "feed",
        "items",
        "cooldownMinutes",
        "minRefreshMinutes",
      ]),
    }),
  },

  // The assistant's files
  {
    pattern: "/assistant/files/:file",
    load: ({ params }) => {
      const documents = "/settings/assistant/documents";
      const memory = reader("/memories");
      return {
        component: "assistant/files",
        messages: ["assistant"],
        props: {
          file: () => params.file,
          ...props(reader(documents), ["documents", "canEdit", "maxLength"]),
          versions: async () =>
            params.file === "memory"
              ? []
              : (
                  await request<Schema<"AssistantDocumentVersions">>(
                    "GET",
                    `${documents}/${params.file}/versions`
                  )
                ).versions,
          ...props(memory, ["memories"]),
          derivedByMemoryId: async () => derivedById(await memory()),
        },
      };
    },
  },

  // Memory
  {
    pattern: "/memory",
    load: ({ query }) => {
      const filter = { type: query.get("type"), q: query.get("q") };
      const memory = reader("/memories", filter);
      return {
        component: "memory/index",
        messages: ["memory", "privacy"],
        props: {
          ...props(memory, ["memories", "autoMemory"]),
          pendingMemories: async () => (await memory()).pending,
          derivedByMemoryId: async () => derivedById(await memory()),
          selectedType: () => filter.type,
          search: () => filter.q,
        },
      };
    },
  },
  {
    pattern: "/memory/import",
    load: () => ({
      component: "memory/import",
      messages: ["memory"],
      props: {
        maxChars: async () =>
          (await request<Schema<"MemoryScreen">>("GET", "/memories"))
            .importMaxChars,
        import: () => null,
      },
    }),
  },
  {
    pattern: "/memory/import/:id",
    load: ({ params }) => ({
      component: "memory/import",
      messages: ["memory"],
      props: {
        // Only the paste box of the first step counts characters.
        maxChars: () => 0,
        import: () => request("GET", `/memory-imports/${params.id}`),
      },
    }),
  },
  {
    pattern: "/privacy/forget/:id",
    load: ({ params }) => ({
      component: "privacy/forget_preview",
      messages: ["privacy"],
      props: {
        deletionRequestId: () => params.id,
        preview: async () =>
          (await request<Schema<"Erasure">>("GET", `/erasures/${params.id}`))
            .preview,
      },
    }),
  },

  // Files, spaces and services
  {
    pattern: "/vault",
    load: ({ query }) => {
      const view = query.get("view") === "trash" ? "trash" : "files";
      const filter = {
        folderId: query.get("folderId"),
        type: query.get("type"),
        q: query.get("q"),
      };
      const vault = reader("/vault", {
        ...filter,
        view: view === "trash" ? view : null,
      });
      const token = query.get("downloadAll");
      return {
        component: "vault/index",
        messages: ["vault"],
        props: {
          ...props(vault, [
            "files",
            "folders",
            "locations",
            "oauthSecrets",
            "activeTransfer",
            "latestTransfer",
            "usedBytes",
            "quotaBytes",
            "deepFileSearch",
          ]),
          currentBackendName: async () => (await vault()).storageName,
          selectedFolderId: () => filter.folderId,
          selectedType: () => filter.type,
          search: () => filter.q,
          view: () => view,
          downloadAll: async () =>
            token
              ? {
                  token,
                  ...(await request<object>(
                    "GET",
                    `/vault/download-all/${encodeURIComponent(token)}/status`
                  )),
                }
              : null,
        },
      };
    },
  },
  {
    pattern: "/spaces",
    load: () => ({
      component: "spaces/index",
      messages: ["spaces"],
      props: { spaces: reader("/spaces") },
    }),
  },
  {
    pattern: "/spaces/:id",
    load: ({ params }) => ({
      component: "spaces/show",
      messages: ["spaces"],
      props: {
        space: async () => {
          const { space, items, candidates } = await request<
            Schema<"SpaceScreen">
          >("GET", `/spaces/${params.id}`);
          return { ...space, items, candidates };
        },
      },
    }),
  },
  {
    pattern: "/connections",
    load: () => {
      const read = reader("/connections");
      return {
        component: "connections/index",
        messages: ["connections"],
        props: {
          available: async () =>
            (await read()).available.map((item) => withNameKeys(item.id, item)),
          connections: async () =>
            (await read()).connections.map((item) =>
              withNameKeys(item.connector, item)
            ),
        },
      };
    },
  },
  {
    // INT-04: the provider's own page, in the browser.
    pattern: "/connections/:connector/start",
    opensBrowser: true,
    load: async ({ params, query }) => {
      try {
        await startConnection(params.connector, query);
        return { to: "/connections" };
      } catch (error) {
        if (error instanceof ApiError && error.status < 500) {
          return { to: "/connections", flash: { error: error.message } };
        }
        throw error;
      }
    },
  },

  // Settings open over the dashboard, whose texts they share
  {
    pattern: `/settings/:section(${SETTINGS_SECTIONS})`,
    load: ({ params }) => ({
      component: "dashboard",
      messages: ["dashboard", "settings", "auth"],
      props: { settingsSection: () => params.section },
    }),
  },
];

export const findPage = createMatcher(PAGES);
