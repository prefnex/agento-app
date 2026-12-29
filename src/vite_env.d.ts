/// <reference types="vite/client" />

interface ImportMetaEnv {
  readonly VITE_DEFAULT_INSTANCE?: string;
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
declare module "~/components/ui/input" {
  import type { ComponentProps } from "react";
  export function Input(props: ComponentProps<"input">): React.JSX.Element;
}
declare module "~/components/ui/field" {
  import type { ComponentProps } from "react";
  export function Field(props: ComponentProps<"div">): React.JSX.Element;
  export function FieldLabel(props: ComponentProps<"label">): React.JSX.Element;
  export function FieldError(props: ComponentProps<"div">): React.JSX.Element;
}
