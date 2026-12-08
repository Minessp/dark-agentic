import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { useQuery } from "@tanstack/react-query";
import { ArrowUp, FileText, Loader2, Paperclip, Plus, Wrench, X } from "lucide-react";
import { Fragment, useEffect, useRef, useState, type ReactNode } from "react";
import { type ToolStatus, useModels } from "./Config";

type Provider = "antigravity" | "claude" | "codex";
type Msg = { role: "user" | "ai"; text: string; tools: string[]; files?: string[]; error?: string };
type ChatEvent = { type: "delta" | "final" | "session" | "tool" | "error"; data: string };

const LABEL: Record<Provider, string> = { antigravity: "Antigravity", claude: "Claude Code", codex: "ChatGPT" };
const SUGGESTIONS = [
  "O que falta para eu começar a produzir?",
  "Cace ideias no nicho de mistérios históricos e me diga quais 3 têm mais chance de dar certo e por quê.",
  "Crie um molde para um canal de curiosidades sobre o espaço, Shorts e vídeos longos.",
  "Agende os vídeos prontos: um por dia às 18h.",
];
const baseName = (p: string) => p.split(/[\\/]/).pop() ?? p;

export default function Chat() {
  const { data: tools } = useQuery({ queryKey: ["tools"], queryFn: () => invoke<ToolStatus[]>("detect_tools") });
  const ready = (tools ?? []).filter((t) => t.kind === "ai" && t.path && t.logged_in).map((t) => t.id as Provider);

  const [provider, setProvider] = useState<Provider | null>(null);
  const active = provider ?? ready[0] ?? null;
  const models = useModels(active ?? "");
  const [model, setModel] = useState("");
  const [sessions, setSessions] = useState<Partial<Record<Provider, string>>>({});
  const [msgs, setMsgs] = useState<Msg[]>([]);
  const [input, setInput] = useState("");
  const [files, setFiles] = useState<string[]>([]);
  const [dragging, setDragging] = useState(false);
  const [busy, setBusy] = useState(false);
  const bottom = useRef<HTMLDivElement>(null);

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
    if (!text || busy || !active) return;
    const sending = files;
    setInput("");
    setFiles([]);
    setBusy(true);
    setMsgs((m) => [...m, { role: "user", text, tools: [], files: sending }, { role: "ai", text: "", tools: [] }]);
    try {
      const sid = await invoke<string | null>("chat_send", { provider: active, model: model || null, message: text, session: sessions[active] ?? null, files: sending });
      if (sid) setSessions((s) => ({ ...s, [active]: sid }));
    } catch (e) {
      setMsgs((m) => [...m.slice(0, -1), { ...m[m.length - 1], error: String(e) }]);
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="relative flex h-full flex-col">
      {dragging && (
        <div className="pointer-events-none absolute inset-3 z-10 grid place-items-center rounded-xl border-2 border-dashed border-ember/60 bg-ink/80 text-[14px] text-white">
          Solte para anexar
        </div>
      )}
      <header className="flex items-center gap-2 border-b border-line px-6 py-3">
        <div className="flex rounded-md border border-line p-0.5">
          {(["antigravity", "claude", "codex"] as Provider[]).map((p) => (
            <button
              key={p}
              disabled={!ready.includes(p) || busy}
              onClick={() => { setProvider(p); setModel(""); }}
              title={ready.includes(p) ? undefined : "Instale e faça login em Config"}
              className={`rounded px-3 py-1 text-[12px] disabled:opacity-35 ${p === active ? "bg-raised text-white" : "text-mute hover:text-white"}`}
            >
              {LABEL[p]}
            </button>
          ))}
        </div>
        {!!models.data?.length && (
          <select
            value={model}
            disabled={busy}
            onChange={(e) => { setModel(e.target.value); setSessions({}); setMsgs([]); }}
            className="rounded-md border border-line bg-ink px-2 py-1 text-[12px] text-mute outline-none"
            aria-label="Modelo"
          >
            <option value="">Modelo padrão</option>
            {models.data.map(([id, label]) => <option key={id} value={id}>{label}</option>)}
          </select>
        )}
        <span className="ml-2 text-[11px] text-mute">Agente com acesso ao Hub e aos arquivos anexados</span>
        <button
          onClick={() => { setMsgs([]); setSessions({}); }}
          disabled={busy}
          className="ml-auto flex items-center gap-1.5 rounded-md px-2 py-1 text-[12px] text-mute hover:text-white disabled:opacity-40"
        >
          <Plus size={14} /> Nova conversa
        </button>
      </header>

      <div className="flex-1 overflow-y-auto px-6 py-6">
        <div className="mx-auto flex max-w-3xl flex-col gap-5">
          {msgs.length === 0 && (
            <div className="mt-16 flex flex-col items-center gap-4">
              <p className="text-[13px] text-mute">
                {active ? `${LABEL[active]} pode ver o status do Hub, caçar e avaliar ideias, criar moldes e vídeos, agendar e ler arquivos.` : "Nenhuma IA pronta. Faça login em Config."}
              </p>
              {active && (
                <div className="grid w-full grid-cols-2 gap-2">
                  {SUGGESTIONS.map((s) => (
                    <button key={s} onClick={() => send(s)} className="rounded-lg border border-line bg-panel px-3 py-2.5 text-left text-[13px] text-white/85 hover:border-mute/50">
                      {s}
                    </button>
                  ))}
                </div>
              )}
            </div>
          )}
          {msgs.map((m, i) =>
            m.role === "user" ? (
              <div key={i} className="flex max-w-[80%] flex-col items-end gap-1.5 self-end">
                {!!m.files?.length && (
                  <div className="flex flex-wrap justify-end gap-1">
                    {m.files.map((f) => <FileChip key={f} path={f} />)}
                  </div>
                )}
                <div className="whitespace-pre-wrap rounded-lg bg-raised px-3.5 py-2 text-[14px] select-text">{m.text}</div>
              </div>
            ) : (
              <div key={i} className="flex flex-col gap-1.5">
                {m.tools.map((t, j) => (
                  <div key={j} className="flex items-center gap-1.5 truncate font-mono text-[11px] text-mute">
                    <Wrench size={11} className="shrink-0" /> {t}
                  </div>
                ))}
                {m.text && <Markdown text={m.text} />}
                {!m.text && !m.error && busy && i === msgs.length - 1 && <Loader2 size={16} className="animate-spin text-mute" />}
                {m.error && <div className="rounded-md border border-ember/30 bg-ember/10 px-3 py-2 text-[13px] text-ember select-text">{m.error}</div>}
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
            <button onClick={attach} disabled={busy} aria-label="Anexar arquivos" className="grid size-8 place-items-center rounded-lg text-mute hover:bg-raised hover:text-white disabled:opacity-40">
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
              placeholder="Pergunte, peça para caçar ideias, criar vídeos, agendar… (arraste arquivos aqui)"
              className="flex-1 resize-none bg-transparent px-2 py-1.5 text-[14px] outline-none placeholder:text-mute/60"
            />
            <button
              onClick={() => send()}
              disabled={!input.trim() || busy || !active}
              aria-label="Enviar"
              className="grid size-8 place-items-center rounded-lg bg-ember text-ink disabled:opacity-30"
            >
              {busy ? <Loader2 size={16} className="animate-spin" /> : <ArrowUp size={16} strokeWidth={2.5} />}
            </button>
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
