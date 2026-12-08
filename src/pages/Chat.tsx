import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useQuery } from "@tanstack/react-query";
import { ArrowUp, Loader2, Plus, Wrench } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { ToolStatus } from "./Config";

type Provider = "gemini" | "claude" | "codex";
type Msg = { role: "user" | "ai"; text: string; tools: string[]; error?: string };
type ChatEvent = { type: "delta" | "final" | "session" | "tool" | "error"; data: string };

const LABEL: Record<Provider, string> = { gemini: "Gemini", claude: "Claude", codex: "ChatGPT" };

export default function Chat() {
  const { data: tools } = useQuery({ queryKey: ["tools"], queryFn: () => invoke<ToolStatus[]>("detect_tools") });
  const ready = (tools ?? []).filter((t) => t.kind === "ai" && t.path && t.logged_in).map((t) => t.id as Provider);

  const [provider, setProvider] = useState<Provider | null>(null);
  const [sessions, setSessions] = useState<Partial<Record<Provider, string>>>({});
  const [msgs, setMsgs] = useState<Msg[]>([]);
  const [input, setInput] = useState("");
  const [busy, setBusy] = useState(false);
  const bottom = useRef<HTMLDivElement>(null);
  const active = provider ?? ready[0] ?? null;

  useEffect(() => {
    bottom.current?.scrollIntoView({ block: "end" });
  }, [msgs]);

  // Patch the last (AI) message as stream events arrive.
  useEffect(() => {
    const un = listen<ChatEvent>("chat", ({ payload: ev }) =>
      setMsgs((m) => {
        const last = m[m.length - 1];
        if (!last || last.role !== "ai") return m;
        const next = { ...last, tools: [...last.tools] };
        if (ev.type === "delta") next.text += ev.data;
        else if (ev.type === "final" && !next.text) next.text = ev.data;
        else if (ev.type === "tool") next.tools.push(ev.data);
        else if (ev.type === "error") next.error = ev.data;
        return [...m.slice(0, -1), next];
      }),
    );
    return () => void un.then((f) => f());
  }, []);

  async function send() {
    const text = input.trim();
    if (!text || busy || !active) return;
    setInput("");
    setBusy(true);
    setMsgs((m) => [...m, { role: "user", text, tools: [] }, { role: "ai", text: "", tools: [] }]);
    try {
      const sid = await invoke<string | null>("chat_send", { provider: active, message: text, session: sessions[active] ?? null });
      if (sid) setSessions((s) => ({ ...s, [active]: sid }));
    } catch (e) {
      setMsgs((m) => [...m.slice(0, -1), { ...m[m.length - 1], error: String(e) }]);
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="flex h-full flex-col">
      <header className="flex items-center gap-2 border-b border-line px-6 py-3">
        <div className="flex rounded-md border border-line p-0.5">
          {(["gemini", "claude", "codex"] as Provider[]).map((p) => (
            <button
              key={p}
              disabled={!ready.includes(p) || busy}
              onClick={() => setProvider(p)}
              title={ready.includes(p) ? undefined : "Instale e faça login em Config"}
              className={`rounded px-3 py-1 text-[12px] disabled:opacity-35 ${p === active ? "bg-raised text-white" : "text-mute hover:text-white"}`}
            >
              {LABEL[p]}
            </button>
          ))}
        </div>
        <button
          onClick={() => {
            setMsgs([]);
            setSessions({});
          }}
          disabled={busy}
          className="ml-auto flex items-center gap-1.5 rounded-md px-2 py-1 text-[12px] text-mute hover:text-white disabled:opacity-40"
        >
          <Plus size={14} /> Nova conversa
        </button>
      </header>

      <div className="flex-1 overflow-y-auto px-6 py-6">
        <div className="mx-auto flex max-w-3xl flex-col gap-5">
          {msgs.length === 0 && (
            <p className="mt-24 text-center text-[13px] text-mute">
              {active ? `Converse com o ${LABEL[active]} pelo seu plano.` : "Nenhuma IA pronta. Faça login em Config."}
            </p>
          )}
          {msgs.map((m, i) =>
            m.role === "user" ? (
              <div key={i} className="max-w-[80%] self-end whitespace-pre-wrap rounded-lg bg-raised px-3.5 py-2 text-[14px] select-text">
                {m.text}
              </div>
            ) : (
              <div key={i} className="flex flex-col gap-1.5">
                {m.tools.map((t, j) => (
                  <div key={j} className="flex items-center gap-1.5 font-mono text-[11px] text-mute">
                    <Wrench size={11} /> {t}
                  </div>
                ))}
                {m.text && <div className="whitespace-pre-wrap text-[14px] leading-relaxed select-text">{m.text}</div>}
                {!m.text && !m.error && busy && i === msgs.length - 1 && <Loader2 size={16} className="animate-spin text-mute" />}
                {m.error && <div className="rounded-md border border-ember/30 bg-ember/10 px-3 py-2 text-[13px] text-ember select-text">{m.error}</div>}
              </div>
            ),
          )}
          <div ref={bottom} />
        </div>
      </div>

      <div className="px-6 pb-5">
        <div className="mx-auto flex max-w-3xl items-end gap-2 rounded-xl border border-line bg-panel p-2 focus-within:border-mute/50">
          <textarea
            value={input}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                send();
              }
            }}
            rows={Math.min(8, input.split("\n").length)}
            placeholder="Peça um roteiro, ideias de título, análise de nicho…"
            className="flex-1 resize-none bg-transparent px-2 py-1.5 text-[14px] outline-none placeholder:text-mute/60"
          />
          <button
            onClick={send}
            disabled={!input.trim() || busy || !active}
            aria-label="Enviar"
            className="grid size-8 place-items-center rounded-lg bg-ember text-ink disabled:opacity-30"
          >
            {busy ? <Loader2 size={16} className="animate-spin" /> : <ArrowUp size={16} strokeWidth={2.5} />}
          </button>
        </div>
      </div>
    </div>
  );
}
