import {
  AppWindow,
  Bot,
  Brain,
  Check,
  Clock,
  Eye,
  FileSearch,
  FileText,
  FolderOpen,
  Hourglass,
  Image,
  Keyboard,
  Lightbulb,
  type LucideIcon,
  MousePointer2,
  MousePointerClick,
  Move,
  MoveVertical,
  PencilLine,
  Plug,
  Square,
  Terminal,
  Type,
  ZoomIn,
} from "lucide-react";
import type { SignActivity, StepGroup } from "./state";

const ICONS: Record<SignActivity["type"], LucideIcon> = {
  check_process: Hourglass,
  click: MousePointerClick,
  drag: Move,
  edit_file: PencilLine,
  list_files: FolderOpen,
  look_around: FolderOpen,
  look_at_image: Image,
  mcp_call: Plug,
  mcp_tools: Plug,
  move: MousePointer2,
  open_app: AppWindow,
  open_program: AppWindow,
  press: Keyboard,
  read_file: FileText,
  read_skill: Lightbulb,
  remember: Lightbulb,
  run: Terminal,
  screenshot: Eye,
  scroll: MoveVertical,
  search_files: FileSearch,
  start_worker: Bot,
  stop_process: Square,
  thinking: Brain,
  type: Type,
  wait: Clock,
  write_file: PencilLine,
  zoom: ZoomIn,
};

function place(index: number, now: number): "done" | "later" | "now" {
  if (index === now) {
    return "now";
  }
  return index < now ? "done" : "later";
}

/** How far it is in the steps it takes one after another (P026 SCN-19). */
export function Progress({
  group,
  label,
}: {
  group: StepGroup;
  label: string;
}) {
  return (
    <div aria-label={label} className="flex gap-1 px-2" role="img">
      {group.steps.map((step, index) => (
        <i
          className="sign-tick"
          data-place={place(index, group.index)}
          // biome-ignore lint/suspicious/noArrayIndexKey: the steps of a group never change their order
          key={`${index}-${step.type}`}
        />
      ))}
    </div>
  );
}

/** All of them, for the user who wants to know what comes. */
export function Steps({
  group,
  nameOf,
}: {
  group: StepGroup;
  nameOf: (step: StepGroup["steps"][number]) => string;
}) {
  return (
    <ol className="sign-steps">
      {group.steps.map((step, index) => {
        const at = place(index, group.index);
        const Icon = at === "done" ? Check : ICONS[step.type];
        return (
          <li
            aria-current={at === "now" ? "step" : undefined}
            className="flex items-center gap-2.5 text-sm"
            data-place={at}
            // biome-ignore lint/suspicious/noArrayIndexKey: the steps of a group never change their order
            key={`${index}-${step.type}`}
          >
            <Icon aria-hidden="true" className="size-4 shrink-0" />
            <bdi className="truncate">{nameOf(step)}</bdi>
          </li>
        );
      })}
    </ol>
  );
}
