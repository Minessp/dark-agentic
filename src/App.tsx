import { useEffect, useState } from "react";
import { BarChart3, Clapperboard, Layers, MessageSquare, Radar, Send, Settings, type LucideIcon } from "lucide-react";
import Chat from "./pages/Chat";
import Config from "./pages/Config";
import Moldes from "./pages/Moldes";

type Page = { id: string; label: string; icon: LucideIcon; phase?: string };

const PAGES: Page[] = [
  { id: "ideias", label: "Ideias", icon: Radar, phase: "F2" },
  { id: "moldes", label: "Moldes", icon: Layers },
  { id: "producao", label: "Produção", icon: Clapperboard, phase: "F3" },
  { id: "fila", label: "Fila", icon: Send, phase: "F4" },
  { id: "painel", label: "Painel", icon: BarChart3, phase: "F5" },
  { id: "chat", label: "Chat IA", icon: MessageSquare },
  { id: "config", label: "Config", icon: Settings },
];

export default function App() {
  const [page, setPage] = useState("config");

  // Ctrl+1..7 jumps between sections.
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

  const current = PAGES.find((p) => p.id === page)!;

  return (
    <div className="flex h-full">
      <nav className="flex w-52 shrink-0 flex-col gap-0.5 border-r border-line bg-panel p-3">
        <div className="mb-5 px-2 pt-1 text-[15px] font-semibold tracking-tight">
          Dark<span className="text-ember">Hub</span>
        </div>
        {PAGES.map((p, i) => (
          <button
            key={p.id}
            onClick={() => setPage(p.id)}
            className={`group flex items-center gap-2.5 rounded-md px-2 py-1.5 text-left text-[13px] transition-colors ${
              p.id === page ? "bg-raised text-white" : "text-mute hover:bg-raised/60 hover:text-white"
            }`}
          >
            <p.icon size={16} strokeWidth={1.75} className={p.id === page ? "text-ember" : ""} />
            <span className="flex-1">{p.label}</span>
            <kbd className="font-mono text-[10px] text-mute/60 opacity-0 group-hover:opacity-100">^{i + 1}</kbd>
          </button>
        ))}
      </nav>
      <main className="min-w-0 flex-1 overflow-y-auto">
        {page === "config" ? (
          <Config />
        ) : page === "chat" ? (
          <Chat />
        ) : page === "moldes" ? (
          <Moldes />
        ) : (
          <div className="grid h-full place-items-center text-sm text-mute">
            {current.label}: chega na fase {current.phase}.
          </div>
        )}
      </main>
    </div>
  );
}
