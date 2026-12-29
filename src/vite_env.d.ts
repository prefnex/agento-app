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
