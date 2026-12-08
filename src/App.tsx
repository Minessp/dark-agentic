import { listen } from "@tauri-apps/api/event";
import { useQueryClient } from "@tanstack/react-query";
import { BarChart3, Clapperboard, Layers, MessageSquare, Radar, Send, Settings, Tv, type LucideIcon } from "lucide-react";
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

  // Ctrl+1..8 jumps between sections.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const n = Number(e.key);
      if (e.ctrlKey && n >= 1 && n <= PAGES.length) {
        e.preventDefault();
        setPage(PAGES[n - 1].id);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // The backend announces every video status/progress change.
  useEffect(() => {
    const un = listen("videos", () => qc.invalidateQueries({ queryKey: ["videos"] }));
    return () => void un.then((f) => f());
  }, [qc]);

  return (
    <div className="flex h-full">
      <nav className="flex w-52 shrink-0 flex-col gap-0.5 border-r border-line bg-panel p-3">
        <div className="mb-5 px-2 pt-1 text-[15px] font-semibold tracking-tight">
          <span aria-hidden className="mr-2 inline-block size-2 translate-y-[-1px] rounded-[2px] bg-chroma" />
          Dark Hub
        </div>
        {PAGES.map((p, i) => (
          <button
            key={p.id}
            onClick={() => setPage(p.id)}
            className={`group flex items-center gap-2.5 rounded-md px-2 py-1.5 text-left text-[13px] transition-colors ${
              p.id === page ? "bg-raised text-white" : "text-mute hover:bg-raised/60 hover:text-white"
            }`}
          >
            <p.icon size={16} strokeWidth={1.75} className={p.id === page ? "text-chroma" : ""} />
            <span className="flex-1">{p.label}</span>
            <kbd className="font-mono text-[10px] text-mute/60 opacity-0 group-hover:opacity-100">^{i + 1}</kbd>
          </button>
        ))}
      </nav>
      <main className="min-w-0 flex-1 overflow-y-auto">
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
