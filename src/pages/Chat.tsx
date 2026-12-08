import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowUp, FileText, ListPlus, Loader2, MessageSquare, Paperclip, Plus, Square, Trash2, Wrench, X } from "lucide-react";
import { Fragment, useEffect, useRef, useState, type ReactNode } from "react";
import { ModelPicker, PROVIDER_LABEL, type Provider } from "../ModelPicker";

type ChatRow = { id: number; title: string; provider: Provider; model: string | null; updated_at: string; running: boolean };
type Msg = { id: number; role: "user" | "ai"; text: string; tools: string[]; files: string[]; error: string | null; queued: boolean };
type ChatEvent = { type: "delta" | "final" | "session" | "tool" | "error"; data: string };

const SUGGESTIONS = [
  "O que falta para eu começar a produzir?",
  "Cace ideias no nicho de mistérios históricos e me diga quais 3 têm mais chance de dar certo e por quê.",
  "Crie um molde para um canal de curiosidades sobre o espaço, Shorts e vídeos longos.",
  "Agende os vídeos prontos: um por dia às 18h.",
];
const baseName = (p: string) => p.split(/[\\/]/).pop() ?? p;
const msgsKey = (id: number | null) => ["chat-msgs", id];

export default function Chat() {
  const qc = useQueryClient();
  const chats = useQuery({ queryKey: ["chats"], queryFn: () => invoke<ChatRow[]>("chat_list") });
  const [current, setCurrent] = useState<number | null>(() => Number(localStorage.getItem("chat.current")) || null);
  const [draft, setDraft] = useState(() => localStorage.getItem("chat.model") ?? "antigravity|");
  const chat = chats.data?.find((c) => c.id === current);
  const msgs = useQuery({ queryKey: msgsKey(current), queryFn: () => invoke<Msg[]>("chat_messages", { id: current }), enabled: current != null });

  const [input, setInput] = useState("");
  const [files, setFiles] = useState<string[]>([]);
  const [dragging, setDragging] = useState(false);
  const bottom = useRef<HTMLDivElement>(null);

  useEffect(() => localStorage.setItem("chat.current", String(current ?? "")), [current]);
  useEffect(() => localStorage.setItem("chat.model", draft), [draft]);
  // A deleted conversation falls back to a new one.
  useEffect(() => {
    if (chats.data && current != null && !chat) setCurrent(null);
  }, [chats.data, current, chat]);
  useEffect(() => {
    bottom.current?.scrollIntoView({ block: "end" });
  }, [msgs.data, current]);

  // Backend owns the conversations; the page only mirrors them.
  useEffect(() => {
    const a = listen<number>("chats", ({ payload: id }) => {
      qc.invalidateQueries({ queryKey: ["chats"] });
      qc.invalidateQueries({ queryKey: msgsKey(id) });
    });
    const b = listen<{ chat_id: number; event: ChatEvent }>("chat", ({ payload: { chat_id, event: ev } }) =>
      qc.setQueryData<Msg[]>(msgsKey(chat_id), (m) => {
        const last = m?.[m.length - 1];
        if (!m || !last || last.role !== "ai") return m;
        const next = { ...last };
        if (ev.type === "delta") next.text += ev.data;
        else if (ev.type === "final" && !next.text) next.text = ev.data;
        else if (ev.type === "tool") next.tools = [...next.tools, ev.data];
        else return m;
        return [...m.slice(0, -1), next];
      }),
    );
    return () => {
      a.then((f) => f());
      b.then((f) => f());
    };
  }, [qc]);

  // Files dropped anywhere on the window become attachments.
  useEffect(() => {
    const un = getCurrentWebview().onDragDropEvent((e) => {
      if (e.payload.type === "over" || e.payload.type === "enter") setDragging(true);
      else if (e.payload.type === "drop") {
        setDragging(false);
        const paths = e.payload.paths;
        setFiles((f) => [...new Set([...f, ...paths])]);
      } else setDragging(false);
    });
    return () => void un.then((f) => f());
  }, []);

  async function attach() {
    const picked = await open({ multiple: true, title: "Anexar arquivos" });
    if (picked) setFiles((f) => [...new Set([...f, ...(Array.isArray(picked) ? picked : [picked])])]);
  }

  async function send(text = input.trim()) {
    if (!text) return;
    let id = current;
    if (id == null) {
      const [provider, model] = draft.split("|");
      id = await invoke<number>("chat_create", { provider, model: model || null });
      setCurrent(id);
    }
    const sending = files;
    setInput("");
    setFiles([]);
    await invoke("chat_send", { id, message: text, files: sending });
  }

  async function remove(c: ChatRow) {
    if (await ask(`Apagar a conversa "${c.title}"?`, { title: "Apagar conversa", kind: "warning" })) await invoke("chat_delete", { id: c.id });
  }

  const [provider, model] = chat ? [chat.provider, chat.model ?? ""] : (draft.split("|") as [Provider, string]);
  const running = !!chat?.running;
  const list = msgs.data ?? [];
  const lastAi = [...list].reverse().find((m) => m.role === "ai");

  return (
    <div className="relative flex h-full">
      {dragging && (
        <div className="pointer-events-none absolute inset-3 z-10 grid place-items-center rounded-xl border-2 border-dashed border-chroma/60 bg-ink/80 text-[14px] text-white">
          Solte para anexar
        </div>
      )}

      <aside className="flex w-60 shrink-0 flex-col border-r border-line">
        <button
          onClick={() => setCurrent(null)}
          className="m-3 flex items-center gap-2 rounded-md border border-line px-3 py-1.5 text-[13px] text-white/90 hover:bg-raised"
        >
          <Plus size={14} /> Nova conversa
        </button>
        <div className="flex-1 overflow-y-auto px-2 pb-3">
          {chats.data?.map((c) => (
            <div
              key={c.id}
              className={`group flex items-center gap-2 rounded-md px-2 py-1.5 ${c.id === current ? "bg-raised" : "hover:bg-raised/60"}`}
            >
              <button onClick={() => setCurrent(c.id)} className="flex min-w-0 flex-1 flex-col text-left">
                <span className={`truncate text-[13px] ${c.id === current ? "text-white" : "text-white/80"}`}>{c.title}</span>
                <span className="truncate text-[11px] text-mute">{PROVIDER_LABEL[c.provider]}</span>
              </button>
              {c.running ? (
                <Loader2 size={13} className="shrink-0 animate-spin text-chroma" aria-label="Respondendo" />
              ) : (
                <button onClick={() => remove(c)} aria-label={`Apagar ${c.title}`} className="shrink-0 text-mute opacity-0 hover:text-white group-hover:opacity-100 focus:opacity-100">
                  <Trash2 size={13} />
                </button>
              )}
            </div>
          ))}
        </div>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        <header className="flex items-center gap-2 border-b border-line px-6 py-3">
          <span className="text-[12px] text-mute">Modelo desta conversa</span>
          <ModelPicker
            label="Modelo desta conversa"
            provider={provider}
            model={model}
            disabled={running}
            onChange={async (p, m) => {
              if (chat) {
                await invoke("chat_set_model", { id: chat.id, provider: p, model: m || null });
                qc.invalidateQueries({ queryKey: ["chats"] });
              } else setDraft(`${p}|${m}`);
            }}
          />
          {running && <span className="text-[11px] text-mute">Pare a resposta para trocar o modelo</span>}
        </header>

        <div className="flex-1 overflow-y-auto px-6 py-6">
          <div className="mx-auto flex max-w-3xl flex-col gap-5">
            {list.length === 0 && (
              <div className="mt-16 flex flex-col items-center gap-4">
                <MessageSquare size={22} className="text-mute" />
                <p className="text-center text-[13px] text-mute">
                  O agente vê o status do Hub, caça e avalia ideias, cria moldes e vídeos, agenda e lê arquivos.
                  <br />
                  Você pode trocar de conversa ou de tela enquanto ele trabalha.
                </p>
                <div className="grid w-full grid-cols-2 gap-2">
                  {SUGGESTIONS.map((s) => (
                    <button key={s} onClick={() => send(s)} className="rounded-lg border border-line bg-panel px-3 py-2.5 text-left text-[13px] text-white/85 hover:border-mute/50">
                      {s}
                    </button>
                  ))}
                </div>
              </div>
            )}
            {list.map((m) =>
              m.role === "user" ? (
                <div key={m.id} className="flex max-w-[80%] flex-col items-end gap-1.5 self-end">
                  {m.files.length > 0 && (
                    <div className="flex flex-wrap justify-end gap-1">
                      {m.files.map((f) => <FileChip key={f} path={f} />)}
                    </div>
                  )}
                  <div className={`whitespace-pre-wrap rounded-lg px-3.5 py-2 text-[14px] select-text ${m.queued ? "border border-dashed border-line text-white/70" : "bg-raised"}`}>{m.text}</div>
                  {m.queued && (
                    <span className="flex items-center gap-1.5 text-[11px] text-mute">
                      Na fila: a IA lê quando terminar a resposta atual
                      <button onClick={() => invoke("chat_unqueue", { messageId: m.id })} aria-label="Tirar da fila" className="hover:text-white">
                        <X size={12} />
                      </button>
                    </span>
                  )}
                </div>
              ) : (
                <div key={m.id} className="flex flex-col gap-1.5">
                  {m.tools.map((t, j) => (
                    <div key={j} className="flex items-center gap-1.5 truncate font-mono text-[11px] text-mute">
                      <Wrench size={11} className="shrink-0" /> {t}
                    </div>
                  ))}
                  {m.text && <Markdown text={m.text} />}
                  {!m.text && running && m.id === lastAi?.id && <Loader2 size={16} className="animate-spin text-mute" />}
                  {m.error === "Interrompido" ? (
                    <span className="text-[12px] text-mute">Interrompido por você</span>
                  ) : (
                    m.error && <div className="rounded-md border border-danger/30 bg-danger/10 px-3 py-2 text-[13px] text-danger select-text">{m.error}</div>
                  )}
                </div>
              ),
            )}
            <div ref={bottom} />
          </div>
        </div>

        <div className="px-6 pb-5">
          <div className="mx-auto max-w-3xl rounded-xl border border-line bg-panel p-2 focus-within:border-mute/50">
            {files.length > 0 && (
              <div className="mb-1.5 flex flex-wrap gap-1 px-1">
                {files.map((f) => <FileChip key={f} path={f} onRemove={() => setFiles(files.filter((x) => x !== f))} />)}
              </div>
            )}
            <div className="flex items-end gap-2">
              <button onClick={attach} aria-label="Anexar arquivos" className="grid size-8 place-items-center rounded-lg text-mute hover:bg-raised hover:text-white">
                <Paperclip size={16} />
              </button>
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
                placeholder={running ? "A IA está trabalhando. O que você escrever entra na fila e ela lê em seguida." : "Pergunte, peça para caçar ideias, criar vídeos, agendar… (arraste arquivos aqui)"}
                className="flex-1 resize-none bg-transparent px-2 py-1.5 text-[14px] outline-none placeholder:text-mute/60"
              />
              {running && (
                <button
                  onClick={() => invoke("chat_stop", { id: current })}
                  aria-label="Parar resposta"
                  title="Parar resposta"
                  className="grid size-8 place-items-center rounded-lg border border-line text-white hover:bg-raised"
                >
                  <Square size={13} fill="currentColor" />
                </button>
              )}
              <button
                onClick={() => send()}
                disabled={!input.trim()}
                aria-label={running ? "Adicionar à fila" : "Enviar"}
                title={running ? "Adicionar à fila" : "Enviar"}
                className="grid size-8 place-items-center rounded-lg bg-chroma text-ink disabled:opacity-30"
              >
                {running ? <ListPlus size={16} /> : <ArrowUp size={16} strokeWidth={2.5} />}
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

function FileChip({ path, onRemove }: { path: string; onRemove?: () => void }) {
  return (
    <span title={path} className="flex max-w-56 items-center gap-1 rounded-md bg-raised px-2 py-0.5 text-[12px] text-white/85">
      <FileText size={12} className="shrink-0 text-mute" />
      <span className="truncate">{baseName(path)}</span>
      {onRemove && (
        <button onClick={onRemove} aria-label={`Remover ${baseName(path)}`} className="text-mute hover:text-white">
          <X size={12} />
        </button>
      )}
    </span>
  );
}

/// Minimal markdown (headings, lists, bold, inline code, code blocks) built as React nodes:
/// model output never becomes raw HTML inside an app that can call native commands.
function Markdown({ text }: { text: string }) {
  const blocks: ReactNode[] = [];
  const lines = text.split("\n");
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (line.startsWith("```")) {
      const code: string[] = [];
      while (++i < lines.length && !lines[i].startsWith("```")) code.push(lines[i]);
      blocks.push(<pre key={i} className="overflow-x-auto rounded-md bg-ink p-3 font-mono text-[12px]">{code.join("\n")}</pre>);
    } else if (/^#{1,4} /.test(line)) {
      blocks.push(<p key={i} className="mt-1 font-semibold">{inline(line.replace(/^#+ /, ""))}</p>);
    } else if (/^\s*([-*]|\d+\.) /.test(line)) {
      const m = line.match(/^(\s*)([-*]|\d+\.) (.*)$/)!;
      blocks.push(
        <div key={i} className="flex gap-2" style={{ paddingLeft: m[1].length * 8 }}>
          <span className="shrink-0 text-mute">{/\d/.test(m[2]) ? m[2] : "•"}</span>
          <span>{inline(m[3])}</span>
        </div>,
      );
    } else if (line.trim() === "") {
      blocks.push(<div key={i} className="h-2" />);
    } else {
      blocks.push(<p key={i}>{inline(line)}</p>);
    }
  }
  return <div className="text-[14px] leading-relaxed select-text">{blocks}</div>;
}

function inline(s: string): ReactNode {
  return s.split(/(\*\*[^*]+\*\*|`[^`]+`)/g).map((part, i) =>
    part.startsWith("**") && part.endsWith("**") ? (
      <strong key={i}>{part.slice(2, -2)}</strong>
    ) : part.startsWith("`") && part.endsWith("`") ? (
      <code key={i} className="rounded bg-ink px-1 font-mono text-[12px]">{part.slice(1, -1)}</code>
    ) : (
      <Fragment key={i}>{part}</Fragment>
    ),
  );
}
