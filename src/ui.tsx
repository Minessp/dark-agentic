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
  banner: string | null;
  avatar: string | null;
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
  "w-full rounded-md border border-line bg-ink px-2.5 py-1.5 text-[13px] outline-none placeholder:text-mute/50 focus:border-chroma/70 disabled:opacity-50";

type BtnProps = ButtonHTMLAttributes<HTMLButtonElement> & { variant?: "primary" | "ghost" | "outline"; busy?: boolean };

export function Button({ variant = "outline", busy, children, className = "", disabled, ...rest }: BtnProps) {
  const look = {
    primary: "bg-chroma text-ink font-medium hover:brightness-110",
    outline: "border border-line text-white/90 hover:bg-raised",
    ghost: "text-mute hover:text-white hover:bg-raised/60",
  }[variant];
  return (
    <button
      {...rest}
      disabled={disabled || busy}
      className={`inline-flex items-center justify-center gap-1.5 rounded-md px-3 py-1.5 text-[13px] transition disabled:opacity-40 ${look} ${className}`}
    >
      {busy && <Loader2 size={14} className="animate-spin" />}
      {children}
    </button>
  );
}

export function Header({ title, sub, children }: { title: string; sub?: string; children?: ReactNode }) {
  return (
    <header className="flex items-end justify-between gap-4 border-b border-line px-7 pt-6 pb-4">
      <div className="min-w-0">
        <h1 className="text-xl font-semibold tracking-tight">{title}</h1>
        {sub && <p className="mt-0.5 text-[13px] text-mute">{sub}</p>}
      </div>
      <div className="flex shrink-0 items-center gap-2">{children}</div>
    </header>
  );
}

export function ErrorNote({ error }: { error: unknown }) {
  if (!error) return null;
  return <p className="rounded-md border border-danger/30 bg-danger/10 px-3 py-2 text-[13px] text-danger select-text">{String(error)}</p>;
}

export function Empty({ children }: { children: ReactNode }) {
  return <div className="grid place-items-center px-8 py-24 text-center text-[13px] leading-relaxed text-mute">{children}</div>;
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
