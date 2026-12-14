import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  BarChart3,
  Clapperboard,
  Layers,
  MessageSquare,
  PanelLeftClose,
  PanelLeftOpen,
  Radar,
  Send,
  Settings,
  Tv,
  X,
  type LucideIcon,
} from "lucide-react";
import { useEffect, useState } from "react";
import Canais from "./pages/Canais";
import Chat from "./pages/Chat";
import Config from "./pages/Config";
import Fila from "./pages/Fila";
import Ideias from "./pages/Ideias";
import Moldes from "./pages/Moldes";
import Painel from "./pages/Painel";
import Producao from "./pages/Producao";
import { listVideos, type Video } from "./ui";

type Page = { id: string; label: string; icon: LucideIcon };
type VideoProgressPayload = {
  id: number;
  status?: Video["status"];
  progress?: string;
  error?: string | null;
};

const ACTIVE_VIDEO_STATUSES = new Set<Video["status"]>(["idea", "script", "voice", "visuals", "render", "thumb"]);
const isVideoUploading = (v: Video) => v.progress.startsWith("Enviando") || v.progress === "Na fila de upload";

const PAGES: Page[] = [
  { id: "canais", label: "Canais", icon: Tv },
  { id: "ideias", label: "Ideias", icon: Radar },
  { id: "moldes", label: "Moldes", icon: Layers },
  { id: "producao", label: "Produção", icon: Clapperboard },
  { id: "fila", label: "Fila", icon: Send },
  { id: "painel", label: "Painel", icon: BarChart3 },
  { id: "chat", label: "Chat IA", icon: MessageSquare },
  { id: "config", label: "Config", icon: Settings },
];

export default function App() {
  const qc = useQueryClient();
  const [page, setPage] = useState("canais");
  const [collapsed, setCollapsed] = useState(() => localStorage.getItem("nav.collapsed") === "1");
  const [drawerOpen, setDrawerOpen] = useState(false);

  useEffect(() => localStorage.setItem("nav.collapsed", collapsed ? "1" : "0"), [collapsed]);

  // WebView2 can leave the surface blank after maximize/fullscreen; nudging a repaint on resize recovers it.
  useEffect(() => {
    let raf = 0;
    const repaint = () => {
      cancelAnimationFrame(raf);
      document.body.style.transform = "translateZ(0)";
      raf = requestAnimationFrame(() => {
        document.body.style.transform = "";
      });
    };
    window.addEventListener("resize", repaint);
    return () => window.removeEventListener("resize", repaint);
  }, []);

  // Ctrl+1..8 jumps between sections; Escape closes the mobile nav drawer.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setDrawerOpen(false);
      const n = Number(e.key);
      if (e.ctrlKey && n >= 1 && n <= PAGES.length) {
        e.preventDefault();
        setPage(PAGES[n - 1].id);
        setDrawerOpen(false);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // Global live sync: every backend mutation or progress tick updates active tabs immediately
  // and marks inactive tabs stale so switching tabs always shows fresh data too.
  useEffect(() => {
    let dead = false;
    const unsubs: (() => void)[] = [];
    const register = (p: Promise<() => void>) =>
      p.then((fn) => {
        if (dead) fn();
        else unsubs.push(fn);
      });

    const syncKeys = (...keys: readonly (readonly unknown[])[]) => {
      for (const queryKey of keys) {
        void qc.invalidateQueries({ queryKey, refetchType: "none" });
        void qc.refetchQueries({ queryKey, type: "active" }, { cancelRefetch: true });
      }
    };

    // Instant 0ms cache patch for live render / upload progress ticks.
    register(
      listen<VideoProgressPayload>("video_progress", ({ payload: p }) => {
        let found = false;
        qc.setQueryData<Video[]>(["videos"], (old) => {
          if (!old) return old;
          const idx = old.findIndex((v) => v.id === p.id);
          if (idx === -1) return old;
          found = true;
          const cur = old[idx];
          const next: Video = {
            ...cur,
            status: p.status ?? cur.status,
            progress: p.progress !== undefined ? p.progress : cur.progress,
            error: p.error !== undefined ? p.error : cur.error,
          };
          const copy = old.slice();
          copy[idx] = next;
          return copy;
        });
        if (!found) syncKeys(["videos"]);
      }),
    );

    register(listen("videos", () => syncKeys(["videos"], ["dashboard"])));
    register(listen("chats", () => syncKeys(["chats"])));
    register(listen("channels", () => syncKeys(["channels"], ["dashboard"])));
    register(listen("molds", () => syncKeys(["molds"])));
    register(listen("ideas", () => syncKeys(["ideas"], ["niches"])));
    register(listen("dashboard", () => syncKeys(["dashboard"])));
    register(listen("settings", () => syncKeys(["settings"])));
    register(listen("vault", () => syncKeys(["vault"])));

    return () => {
      dead = true;
      unsubs.forEach((fn) => fn());
    };
  }, [qc]);

  const chats = useQuery({
    queryKey: ["chats"],
    queryFn: () => invoke<{ id: number; running: boolean }[]>("chat_list"),
    refetchInterval: (q) => (q.state.data?.some((c) => c.running) ? 2000 : false),
  });
  const videos = useQuery({
    queryKey: ["videos"],
    queryFn: listVideos,
    refetchInterval: (q) =>
      q.state.data?.some((v) => ACTIVE_VIDEO_STATUSES.has(v.status) || isVideoUploading(v)) ? 1500 : false,
  });

  const busyPages: Record<string, boolean> = {
    chat: !!chats.data?.some((c) => c.running),
    producao: !!videos.data?.some((v) => ACTIVE_VIDEO_STATUSES.has(v.status)),
    fila: !!videos.data?.some((v) => isVideoUploading(v)),
  };

  const pickPage = (id: string) => {
    setPage(id);
    setDrawerOpen(false);
  };

  return (
    <div className="relative flex h-full overflow-hidden bg-ink text-fg">
      {/* Narrow-viewport drawer overlay */}
      {drawerOpen && (
        <div role="dialog" aria-label="Menu de navegação" className="fixed inset-0 z-40 flex lg:hidden">
          <button aria-label="Fechar menu" onClick={() => setDrawerOpen(false)} className="fixed inset-0 bg-black/60" />
          <nav className="ui-drawer-left relative z-10 flex w-56 flex-col gap-0.5 border-r border-line bg-panel p-3">
            <div className="mb-5 flex items-center justify-between px-2 pt-1">
              <Brand />
              <button
                onClick={() => setDrawerOpen(false)}
                aria-label="Fechar menu"
                className="rounded-md p-1 text-mute hover:bg-raised hover:text-fg"
              >
                <X size={15} />
              </button>
            </div>
            <NavItems page={page} compact={false} busyPages={busyPages} onPick={pickPage} />
          </nav>
        </div>
      )}

      {/* Persistent rail: compact icon bar below lg (or when collapsed on desktop). Instant snap, no width layout animation. */}
      <nav
        aria-label="Navegação principal"
        className={`flex shrink-0 flex-col gap-0.5 border-r border-line bg-panel ${
          collapsed ? "w-14 items-center px-2 py-3" : "w-14 items-center px-2 py-3 lg:w-56 lg:items-stretch lg:p-3"
        }`}
      >
        <div className={`mb-5 flex items-center pt-1 ${collapsed ? "justify-center" : "justify-center lg:justify-between lg:px-2"}`}>
          <div className={collapsed ? "hidden" : "hidden lg:block"}>
            <Brand />
          </div>
          {/* Below lg: opens the labeled drawer */}
          <button
            onClick={() => setDrawerOpen(true)}
            aria-label="Expandir menu"
            title="Expandir menu"
            className="grid size-8 place-items-center rounded-md text-mute hover:bg-raised hover:text-fg lg:hidden"
          >
            <PanelLeftOpen size={16} />
          </button>
          {/* At lg+: toggles compact rail vs full sidebar */}
          <button
            onClick={() => setCollapsed((c) => !c)}
            aria-label={collapsed ? "Expandir barra lateral" : "Recolher barra lateral"}
            title={collapsed ? "Expandir barra lateral" : "Recolher barra lateral"}
            className="hidden size-7 place-items-center rounded-md text-mute hover:bg-raised hover:text-fg lg:grid"
          >
            {collapsed ? <PanelLeftOpen size={15} /> : <PanelLeftClose size={15} />}
          </button>
        </div>

        <NavItems page={page} compact={collapsed} responsiveCompact={!collapsed} busyPages={busyPages} onPick={pickPage} />
      </nav>

      <main className="min-w-0 flex-1 overflow-y-auto overflow-x-hidden">
        {page === "canais" && <Canais />}
        {page === "ideias" && <Ideias onProduced={() => setPage("producao")} />}
        {page === "moldes" && <Moldes />}
        {page === "producao" && <Producao />}
        {page === "fila" && <Fila />}
        {page === "painel" && <Painel />}
        {page === "chat" && <Chat />}
        {page === "config" && <Config />}
      </main>
    </div>
  );
}

function Brand() {
  return (
    <div className="flex items-center gap-2 font-display text-[16px] font-bold tracking-[-0.02em] text-fg">
      <span aria-hidden className="grid size-5 place-items-center rounded-[5px] bg-ember/15 ring-1 ring-ember/40">
        <span className="size-2 rounded-[2px] bg-ember" />
      </span>
      Dark Hub
    </div>
  );
}

function NavItems({
  page,
  compact,
  responsiveCompact = false,
  busyPages = {},
  onPick,
}: {
  page: string;
  compact: boolean;
  responsiveCompact?: boolean;
  busyPages?: Record<string, boolean>;
  onPick: (id: string) => void;
}) {
  return (
    <>
      {PAGES.map((p, i) => {
        const active = p.id === page;
        const busy = !!busyPages[p.id];
        const labelVisibility = compact ? "hidden" : responsiveCompact ? "hidden lg:inline" : "inline";
        const kbdVisibility = compact ? "hidden" : responsiveCompact ? "hidden lg:inline" : "inline";
        return (
          <button
            key={p.id}
            onClick={() => onPick(p.id)}
            title={`${p.label}${busy ? " (em execução)" : ""} (Ctrl+${i + 1})`}
            aria-current={active ? "page" : undefined}
            className={`group relative flex items-center rounded-md text-left text-[13px] transition-colors ${
              compact
                ? "size-9 justify-center"
                : responsiveCompact
                  ? "size-9 justify-center lg:h-auto lg:w-full lg:justify-start lg:gap-2.5 lg:px-2.5 lg:py-1.5"
                  : "w-full gap-2.5 px-2.5 py-1.5"
            } ${active ? "bg-raised font-medium text-fg ring-1 ring-inset ring-line" : "text-mute hover:bg-raised/60 hover:text-fg"}`}
          >
            <p.icon size={16} strokeWidth={active ? 2 : 1.75} className={active ? "shrink-0 text-ember" : "shrink-0"} />
            <span className={`flex-1 truncate ${labelVisibility}`}>{p.label}</span>
            {busy && (
              <span
                aria-label={`${p.label} em execução`}
                className={`size-2 shrink-0 animate-pulse rounded-full bg-ember ${
                  compact ? "absolute top-1.5 right-1.5" : responsiveCompact ? "absolute top-1.5 right-1.5 lg:static" : ""
                }`}
              />
            )}
            <kbd className={`font-mono text-[10px] text-mute/70 opacity-0 transition-opacity group-hover:opacity-100 ${kbdVisibility}`}>
              ^{i + 1}
            </kbd>
          </button>
        );
      })}
    </>
  );
}
