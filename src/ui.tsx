import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { Loader2 } from "lucide-react";
import type { ButtonHTMLAttributes, ReactNode } from "react";

export type Channel = {
  id: number;
  name: string;
  handle: string | null;
  youtube_channel_id: string | null;
  identity: Partial<{
    name: string;
    handle: string;
    description: string;
    keywords: string[];
    tagline: string;
    colors: [string, string];
    country: string;
    language: string;
  }>;
  subscribers: number | null;
  connected: boolean;
  has_previous_identity: boolean;
  banner: string | null;
  avatar: string | null;
  watermark: string | null;
};

export type Video = {
  id: number;
  mold_id: number | null;
  mold_name: string | null;
  channel_id: number | null;
  channel_name: string | null;
  format: "long" | "short";
  status: "idea" | "script" | "voice" | "visuals" | "render" | "thumb" | "ready" | "scheduled" | "published" | "failed";
  title: string | null;
  description: string | null;
  tags: string[];
  error: string | null;
  progress: string;
  youtube_video_id: string | null;
  publish_at: string | null;
  created_at: string;
  file: string | null;
  thumb: string | null;
};

export const listChannels = () => invoke<Channel[]>("list_channels");
export const listVideos = () => invoke<Video[]>("list_videos");

/// Local file -> URL the webview can load. `v` busts the cache after regeneration.
export const fileUrl = (path: string, v?: number | string) => convertFileSrc(path) + (v ? `?v=${v}` : "");

export const input =
  "w-full min-w-0 rounded-md border border-line bg-ink px-2.5 py-1.5 text-[13px] text-fg outline-none transition-colors placeholder:text-mute/85 focus:border-fg/60 disabled:opacity-50";

type BtnProps = ButtonHTMLAttributes<HTMLButtonElement> & { variant?: "primary" | "ghost" | "outline"; busy?: boolean };

export function Button({ variant = "outline", busy, children, className = "", disabled, ...rest }: BtnProps) {
  const look = {
    primary: "bg-fg text-ink font-semibold hover:bg-white",
    outline: "border border-line bg-panel text-fg/90 hover:border-mute/45 hover:bg-raised hover:text-fg",
    ghost: "text-mute hover:bg-raised/70 hover:text-fg",
  }[variant];
  return (
    <button
      {...rest}
      disabled={disabled || busy}
      className={`ui-press inline-flex shrink-0 items-center justify-center gap-1.5 rounded-md px-3 py-1.5 text-[13px] disabled:opacity-40 ${look} ${className}`}
    >
      {busy && <Loader2 size={14} className="animate-spin" />}
      {children}
    </button>
  );
}

export function Header({ title, sub, children }: { title: string; sub?: string; children?: ReactNode }) {
  return (
    <header className="flex flex-wrap items-end justify-between gap-x-4 gap-y-3 border-b border-line px-4 pt-5 pb-4 sm:px-6 lg:px-7">
      <div className="min-w-0">
        <h1 className="font-display text-[22px] font-semibold leading-tight tracking-[-0.02em] text-fg">{title}</h1>
        {sub && <p className="mt-1 text-[13px] text-mute">{sub}</p>}
      </div>
      {children && <div className="flex min-w-0 max-w-full flex-wrap items-center gap-2">{children}</div>}
    </header>
  );
}

export function SectionHeading({ children, className = "" }: { children: ReactNode; className?: string }) {
  return <h2 className={`text-[13px] font-medium text-mute ${className}`}>{children}</h2>;
}

export function ErrorNote({ error }: { error: unknown }) {
  if (!error) return null;
  return (
    <p role="alert" className="break-words rounded-md border border-danger/35 bg-danger/10 px-3 py-2 text-[13px] text-danger select-text">
      {String(error)}
    </p>
  );
}

export function Empty({ children }: { children: ReactNode }) {
  return (
    <div role="status" className="grid place-items-center px-6 py-16 text-center text-[13px] leading-relaxed text-mute sm:py-24">
      {children}
    </div>
  );
}

export const STATUS_LABEL: Record<Video["status"], string> = {
  idea: "Na fila",
  script: "Roteiro",
  voice: "Narração",
  visuals: "Imagens",
  render: "Render",
  thumb: "Thumbnail",
  ready: "Pronto",
  scheduled: "Agendado",
  published: "Publicado",
  failed: "Falhou",
};

export const fmt = (n: number) => new Intl.NumberFormat("pt-BR", { notation: n >= 10000 ? "compact" : "standard", maximumFractionDigits: 1 }).format(n);
