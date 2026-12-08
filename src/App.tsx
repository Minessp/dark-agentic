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

type Page = { id: string; label: string; icon: LucideIcon };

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

  // The backend announces every video and chat state change.
  useEffect(() => {
    const unV = listen("videos", () => qc.invalidateQueries({ queryKey: ["videos"] }));
    const unC = listen("chats", () => qc.invalidateQueries({ queryKey: ["chats"] }));
    return () => {
      void unV.then((f) => f());
      void unC.then((f) => f());
    };
  }, [qc]);

  const chats = useQuery({
    queryKey: ["chats"],
    queryFn: () => invoke<{ id: number; running: boolean }[]>("chat_list"),
  });
  const chatRunning = !!chats.data?.some((c) => c.running);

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
            <NavItems page={page} compact={false} chatRunning={chatRunning} onPick={pickPage} />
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

        <NavItems page={page} compact={collapsed} responsiveCompact={!collapsed} chatRunning={chatRunning} onPick={pickPage} />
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
  chatRunning = false,
  onPick,
}: {
  page: string;
  compact: boolean;
  responsiveCompact?: boolean;
  chatRunning?: boolean;
  onPick: (id: string) => void;
}) {
  return (
    <>
      {PAGES.map((p, i) => {
        const active = p.id === page;
        const busy = p.id === "chat" && chatRunning;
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
                aria-label="Chat em execução"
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
