/// <reference types="vite/client" />

interface ImportMetaEnv {
  readonly VITE_SERVER_URL: string;
}

// The site's screens are checked in the core, with the server's own types.
declare module "~/app";
declare module "~/components/ui/button" {
  import type { ComponentProps } from "react";
  export function Button(
    props: ComponentProps<"button"> & {
      size?: "default" | "icon" | "lg" | "sm";
      variant?: "default" | "destructive" | "ghost" | "secondary";
    }
  ): React.JSX.Element;
}
declare module "~/components/common/page_header" {
  export default function PageHeader(props: {
    title: string;
  }): React.JSX.Element;
}
declare module "~/layouts/app" {
  import type { ReactNode } from "react";
  export default function AppLayout(props: {
    children: ReactNode;
  }): React.JSX.Element;
}
declare module "~/layouts/app_full_bleed" {
  import type { ReactNode } from "react";
  export default function AppFullBleedLayout(props: {
    children: ReactNode;
  }): React.JSX.Element;
}
