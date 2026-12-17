import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  ArrowUp,
  Check,
  ChevronDown,
  ChevronRight,
  FileText,
  History,
  Loader2,
  MessageSquare,
  Minimize2,
  Paperclip,
  Plus,
  Slash,
  Square,
  Trash2,
  X,
} from "lucide-react";
import { Fragment, useEffect, useMemo, useRef, useState, type ClipboardEvent, type ReactNode } from "react";
import { ModelPicker, PROVIDER_LABEL, type Provider } from "../ModelPicker";
import { useSettings } from "./Config";
import { fileUrl } from "../ui";

type ChatRow = {
  id: number;
  title: string;
  provider: Provider;
  model: string | null;
  updated_at: string;
  running: boolean;
  running_count: number;
  context_tokens: number;
  context_window: number;
  has_session: boolean;
};
type ActivityStep = { key: string; label: string; detail?: string | null; state: "running" | "done" | "error" };
type Msg = {
  id: number;
  role: "user" | "ai";
  text: string;
  thinking: string;
  status: string;
  started_at: number | null;
  last_activity_at: number | null;
  last_log: string | null;
  steps: ActivityStep[];
  files: string[];
  error: string | null;
  queued: boolean;
  running: boolean;
};
type SlashCommand = {
  name: string;
  description: string;
  hint?: string | null;
  category: string;
  immediate: boolean;
};
type ChatEvent =
  | { type: "delta" | "final" | "thinking" | "error" | "session"; data: string }
  | {
      type: "activity";
      data: {
        steps: ActivityStep[];
        status: string;
        last_activity_at?: number | null;
        last_log?: string | null;
      };
    };
type ChatPayload = { chat_id: number; ai_id?: number; event: ChatEvent };

const SUGGESTIONS = [
  "O que falta para eu começar a produzir?",
  "Cace ideias virais dos últimos 2 meses no nicho de mistérios históricos e diga quais 3 têm mais potencial.",
  "Crie um molde para um canal de curiosidades sobre o espaço, Shorts e vídeos longos.",
  "Crie uma playlist no meu canal conectado para organizar a série de vídeos publicados.",
];
const baseName = (p: string) => p.split(/[\\/]/).pop() ?? p;
const isImagePath = (p: string) => /\.(png|jpe?g|webp|gif|bmp)$/i.test(p);
const msgsKey = (id: number | null) => ["chat-msgs", id];

type DraftState = { input: string; files: string[] };
const DRAFTS_KEY = "chat.drafts";
const draftKey = (id: number | null) => (id == null ? "new" : String(id));
function loadDrafts(): Record<string, DraftState> {
  try {
    const raw = localStorage.getItem(DRAFTS_KEY);
    return raw ? (JSON.parse(raw) as Record<string, DraftState>) : {};
  } catch {
    return {};
  }
}
function readDraft(id: number | null): DraftState {
  return loadDrafts()[draftKey(id)] ?? { input: "", files: [] };
}
function saveDraft(id: number | null, input: string, files: string[]) {
  const map = loadDrafts();
  const key = draftKey(id);
  if (!input && files.length === 0) delete map[key];
  else map[key] = { input, files };
  try {
    localStorage.setItem(DRAFTS_KEY, JSON.stringify(map));
  } catch {
    // Ignore storage quota errors
  }
}

function fileToDataUrl(file: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result ?? ""));
    reader.onerror = () => reject(new Error("Não foi possível ler a imagem da área de transferência."));
    reader.readAsDataURL(file);
  });
}

function formatTokens(n: number): string {
  if (n >= 1_000_000) {
    const m = n / 1_000_000;
    return `${Number.isInteger(m) ? m : m.toFixed(1)}M`;
  }
  if (n >= 1000) return `${Math.round(n / 1000)}k`;
  return `${n}`;
}

function formatElapsed(sec: number): string {
  const s = Math.max(0, Math.floor(sec));
  const m = Math.floor(s / 60);
  const r = s % 60;
  return m > 0 ? `${m}:${String(r).padStart(2, "0")}` : `${r}s`;
}

export default function Chat() {
  const qc = useQueryClient();
  const chats = useQuery({
    queryKey: ["chats"],
    queryFn: () => invoke<ChatRow[]>("chat_list"),
    refetchInterval: (q) => (q.state.data?.some((c) => c.running) ? 2000 : false),
  });
  const settings = useSettings();
  const appDefaultDraft = `${settings.data?.default_llm ?? "antigravity"}|${settings.data?.default_model ?? ""}`;
  const [current, setCurrent] = useState<number | null>(() => Number(localStorage.getItem("chat.current")) || null);
  const [draftOverride, setDraftOverride] = useState<string | null>(null);
  const draft = draftOverride ?? appDefaultDraft;
  const setDraft = (v: string) => setDraftOverride(v);
  const [historyOpen, setHistoryOpen] = useState(false);
  const chat = chats.data?.find((c) => c.id === current);
  const running = !!chat?.running;
  const runningCount = chat?.running_count ?? (running ? 1 : 0);
  const [provider, model] = chat ? [chat.provider, chat.model ?? ""] : (draft.split("|") as [Provider, string]);

  const msgs = useQuery({
    queryKey: msgsKey(current),
    queryFn: () => invoke<Msg[]>("chat_messages", { id: current }),
    enabled: current != null,
    refetchInterval: running ? 2000 : false,
  });

  const slashCommands = useQuery({
    queryKey: ["slash-commands", provider],
    queryFn: () => invoke<SlashCommand[]>("chat_slash_commands", { provider }),
    staleTime: 60_000,
  });

  const [input, setInput] = useState(() => readDraft(current).input);
  const [files, setFiles] = useState<string[]>(() => readDraft(current).files);
  const draftOwnerRef = useRef<string>(draftKey(current));
  const [pasteError, setPasteError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [pasting, setPasting] = useState(false);
  const [compacting, setCompacting] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [slashIdx, setSlashIdx] = useState(0);
  const [slashDismissed, setSlashDismissed] = useState<string | null>(null);
  const bottom = useRef<HTMLDivElement>(null);
  const scrollBoxRef = useRef<HTMLDivElement>(null);
  const stickToBottomRef = useRef(true);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const slashListRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const key = draftKey(current);
    if (draftOwnerRef.current === key) return;
    draftOwnerRef.current = key;
    const saved = readDraft(current);
    setInput(saved.input);
    setFiles(saved.files);
  }, [current]);

  useEffect(() => {
    if (draftOwnerRef.current !== draftKey(current)) return;
    saveDraft(current, input, files);
  }, [current, input, files]);

  const slashMatch = input.match(/^\/([^\s\n]*)$/);
  const slashQuery = slashMatch ? slashMatch[1].toLowerCase() : null;
  const slashOpen = slashQuery !== null && slashDismissed !== input;

  const filteredSlash = useMemo(() => {
    if (slashQuery === null) return [];
    const all = slashCommands.data ?? [];
    if (!slashQuery) return all.slice(0, 60);
    const ranked: { cmd: SlashCommand; score: number; idx: number }[] = [];
    all.forEach((cmd, idx) => {
      const name = cmd.name.toLowerCase();
      const desc = cmd.description.toLowerCase();
      const cat = cmd.category.toLowerCase();
      let score = -1;
      if (name === slashQuery) score = 0;
      else if (name.startsWith(slashQuery)) score = 1;
      else if (name.includes(slashQuery)) score = 2;
      else if (desc.includes(slashQuery) || cat.includes(slashQuery)) score = 3;
      if (score >= 0) ranked.push({ cmd, score, idx });
    });
    ranked.sort((a, b) => a.score - b.score || a.idx - b.idx);
    return ranked.slice(0, 60).map((r) => r.cmd);
  }, [slashCommands.data, slashQuery]);

  useEffect(() => {
    setSlashIdx(0);
  }, [slashQuery]);

  useEffect(() => {
    if (!slashOpen) return;
    const activeEl = slashListRef.current?.querySelector<HTMLElement>(`[data-slash-idx="${slashIdx}"]`);
    activeEl?.scrollIntoView({ block: "nearest" });
  }, [slashOpen, slashIdx]);

  useEffect(() => localStorage.setItem("chat.current", String(current ?? "")), [current]);
  useEffect(() => localStorage.setItem("chat.model", draft), [draft]);
  // If localStorage points to a conversation that no longer exists, fall back to a new one.
  useEffect(() => {
    if (chats.isSuccess && !chats.isFetching && current != null && !chat) setCurrent(null);
  }, [chats.isSuccess, chats.isFetching, current, chat]);
  useEffect(() => {
    stickToBottomRef.current = true;
    bottom.current?.scrollIntoView({ block: "end" });
  }, [current]);
  useEffect(() => {
    if (stickToBottomRef.current) bottom.current?.scrollIntoView({ block: "end" });
  }, [msgs.data]);
  useEffect(() => {
    if (!historyOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setHistoryOpen(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [historyOpen]);

  // Backend owns the conversations; the page mirrors both live deltas and DB state changes.
  useEffect(() => {
    let dead = false;
    const unsubs: (() => void)[] = [];
    const register = (p: Promise<() => void>) =>
      p.then((fn) => {
        if (dead) fn();
        else unsubs.push(fn);
      });

    register(
      listen<number>("chats", ({ payload: id }) => {
        void qc.refetchQueries({ queryKey: ["chats"] }, { cancelRefetch: true });
        void qc.refetchQueries({ queryKey: msgsKey(id) }, { cancelRefetch: true });
      }),
    );

    register(
      listen<ChatPayload>("chat", ({ payload: { chat_id, ai_id, event: ev } }) => {
        let missingTarget = false;
        qc.setQueryData<Msg[]>(msgsKey(chat_id), (m) => {
          if (!m || m.length === 0) {
            missingTarget = true;
            return m;
          }
          let idx = ai_id != null ? m.findIndex((x) => x.id === ai_id) : -1;
          if (idx === -1) {
            for (let i = m.length - 1; i >= 0; i--) {
              if (m[i].role === "ai") {
                idx = i;
                break;
              }
            }
          }
          if (idx === -1) {
            missingTarget = true;
            return m;
          }
          const target = m[idx];
          const next = { ...target };
          if (ev.type === "delta") {
            next.text += ev.data;
            next.last_activity_at = Date.now();
          } else if (ev.type === "final" && !next.text) {
            next.text = ev.data;
            next.last_activity_at = Date.now();
          } else if (ev.type === "thinking") {
            next.thinking += ev.data;
            next.last_activity_at = Date.now();
          } else if (ev.type === "activity") {
            next.steps = ev.data.steps;
            next.status = ev.data.status;
            if (ev.data.last_activity_at != null) next.last_activity_at = ev.data.last_activity_at;
            if (ev.data.last_log !== undefined) next.last_log = ev.data.last_log;
          } else if (ev.type === "error") next.error = ev.data;
          else return m;
          const copy = m.slice();
          copy[idx] = next;
          return copy;
        });
        if (missingTarget) {
          void qc.refetchQueries({ queryKey: msgsKey(chat_id) }, { cancelRefetch: true });
        }
      }),
    );

    return () => {
      dead = true;
      unsubs.forEach((fn) => fn());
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

  // Allow Ctrl+V image paste anywhere on the Chat screen even if the textarea isn't focused.
  useEffect(() => {
    const onWinPaste = (e: globalThis.ClipboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (target && (target.tagName === "TEXTAREA" || target.tagName === "INPUT" || target.isContentEditable)) return;
      const images = Array.from(e.clipboardData?.items ?? [])
        .filter((it) => it.kind === "file" && it.type.startsWith("image/"))
        .map((it) => it.getAsFile())
        .filter((f): f is File => f !== null);
      if (images.length === 0) return;
      e.preventDefault();
      void savePastedImages(images);
    };
    window.addEventListener("paste", onWinPaste);
    return () => window.removeEventListener("paste", onWinPaste);
  }, []);

  async function attach() {
    const picked = await open({ multiple: true, title: "Anexar arquivos" });
    if (picked) setFiles((f) => [...new Set([...f, ...(Array.isArray(picked) ? picked : [picked])])]);
  }

  async function savePastedImages(blobs: File[]) {
    if (blobs.length === 0) return;
    setPasteError(null);
    setPasting(true);
    try {
      const saved: string[] = [];
      for (const blob of blobs) {
        const dataBase64 = await fileToDataUrl(blob);
        const path = await invoke<string>("chat_save_attachment", { dataBase64, mime: blob.type || "image/png" });
        saved.push(path);
      }
      setFiles((f) => [...new Set([...f, ...saved])]);
    } catch (e) {
      setPasteError(String(e));
    } finally {
      setPasting(false);
    }
  }

  function handlePaste(e: ClipboardEvent<HTMLTextAreaElement>) {
    const items = Array.from(e.clipboardData?.items ?? []);
    const images = items
      .filter((it) => it.kind === "file" && it.type.startsWith("image/"))
      .map((it) => it.getAsFile())
      .filter((f): f is File => f !== null);
    if (images.length === 0) return;
    // Keep normal text pasting when clipboard also carries plain text alongside an image;
    // for pure image copies (screenshots, Copy Image), intercept so nothing stray is inserted.
    if (!e.clipboardData.getData("text/plain")) e.preventDefault();
    void savePastedImages(images);
  }

  function pickSlash(cmd: SlashCommand, forceInsert = false) {
    setSlashDismissed(null);
    if (!forceInsert && cmd.immediate) {
      void send(`/${cmd.name}`);
      return;
    }
    setInput(`/${cmd.name} `);
    window.requestAnimationFrame(() => inputRef.current?.focus());
  }

  async function send(rawText?: string) {
    const typed = (rawText ?? input).trim();
    const sending = rawText !== undefined ? [] : files;
    if (!typed && sending.length === 0) return;

    // Handle local app-level slash commands immediately without creating an AI turn.
    if (sending.length === 0 && typed.startsWith("/")) {
      const cmdToken = typed.split(/\s+/, 1)[0].toLowerCase();
      if (cmdToken === "/nova" || cmdToken === "/new" || cmdToken === "/clear") {
        setCurrent(null);
        setInput("");
        setFiles([]);
        setPasteError(null);
        setNotice(null);
        return;
      }
      if (cmdToken === "/compact" || cmdToken === "/compactar") {
        setInput("");
        if (!chat) {
          setNotice("Nenhuma conversa ativa para compactar.");
          return;
        }
        if (running) {
          setNotice("Pare as respostas em andamento antes de compactar a conversa.");
          return;
        }
        setNotice(null);
        await compact();
        return;
      }
      if (cmdToken === "/parar" || cmdToken === "/stop") {
        setInput("");
        if (current != null && running) {
          setNotice(null);
          await invoke("chat_stop", { id: current });
        } else {
          setNotice("Nenhuma resposta em andamento nesta conversa.");
        }
        return;
      }
    }

    const text =
      typed ||
      (sending.length === 1 && isImagePath(sending[0])
        ? "Analise a imagem anexada."
        : sending.every(isImagePath)
          ? "Analise as imagens anexadas."
          : "Analise os arquivos anexados.");
    if (rawText === undefined) saveDraft(current, "", []);
    let id = current;
    if (id == null) {
      const [p, m] = draft.split("|") as [Provider, string];
      id = await invoke<number>("chat_create", { provider: p, model: m || null });
      const createdId = id;
      qc.setQueryData<ChatRow[]>(["chats"], (old) => [
        {
          id: createdId,
          title: text.slice(0, 60),
          provider: p,
          model: m || null,
          updated_at: new Date().toISOString(),
          running: true,
          running_count: 1,
          context_tokens: 0,
          context_window: provider === "claude" ? 200_000 : provider === "codex" ? 400_000 : 1_000_000,
          has_session: false,
        },
        ...(old ?? []),
      ]);
      setCurrent(createdId);
    }
    setInput("");
    setFiles([]);
    setPasteError(null);
    setNotice(null);
    setSlashDismissed(null);
    stickToBottomRef.current = true;
    await invoke("chat_send", { id, message: text, files: sending });
    void qc.refetchQueries({ queryKey: ["chats"] }, { cancelRefetch: true });
    void qc.refetchQueries({ queryKey: msgsKey(id) }, { cancelRefetch: true });
  }

  async function remove(c: ChatRow) {
    if (await ask(`Apagar a conversa "${c.title}"?`, { title: "Apagar conversa", kind: "warning" })) {
      saveDraft(c.id, "", []);
      if (c.id === current) setCurrent(null);
      await invoke("chat_delete", { id: c.id });
    }
  }

  async function compact() {
    if (!chat || running) return;
    setCompacting(true);
    try {
      await invoke("chat_compact", { id: chat.id });
      void qc.refetchQueries({ queryKey: ["chats"] }, { cancelRefetch: true });
    } finally {
      setCompacting(false);
    }
  }

  const contextWindow = chat?.context_window || 200_000;
  const contextPct = chat && contextWindow > 0 ? Math.min(100, Math.round((chat.context_tokens / contextWindow) * 100)) : 0;
  const heavyContext = contextPct >= 80;
  const list = msgs.data ?? [];

  const sidebarContent = (
    <>
      <div className="flex items-center gap-2 p-3">
        <button
          onClick={() => {
            setCurrent(null);
            setHistoryOpen(false);
          }}
          className="ui-press flex flex-1 items-center gap-2 rounded-md border border-line px-3 py-1.5 text-[13px] text-fg/90 hover:bg-raised"
        >
          <Plus size={14} /> Nova conversa
        </button>
        <button
          onClick={() => setHistoryOpen(false)}
          aria-label="Fechar conversas"
          className="rounded-md p-1.5 text-mute hover:bg-raised hover:text-fg md:hidden"
        >
          <X size={14} />
        </button>
      </div>
      <div className="flex-1 overflow-y-auto px-2 pb-3">
        {chats.data?.map((c) => (
          <div
            key={c.id}
            className={`group flex items-center gap-2 rounded-md px-2 py-1.5 transition-colors ${
              c.id === current ? "bg-raised" : "hover:bg-raised/60"
            }`}
          >
            <button
              onClick={() => {
                setCurrent(c.id);
                setHistoryOpen(false);
              }}
              className="flex min-w-0 flex-1 flex-col text-left"
            >
              <span className={`truncate text-[13px] ${c.id === current ? "font-medium text-fg" : "text-fg/80"}`}>{c.title}</span>
              <span className="truncate font-mono text-[10.5px] text-mute">{PROVIDER_LABEL[c.provider]}</span>
            </button>
            {c.running ? (
              <span className="inline-flex shrink-0 items-center gap-1 text-ember" aria-label="Respondendo">
                {c.running_count > 1 && <span className="font-mono text-[10px] font-medium tabular-nums">{c.running_count}</span>}
                <Loader2 size={13} className="animate-spin" />
              </span>
            ) : (
              <button
                onClick={() => remove(c)}
                aria-label={`Apagar ${c.title}`}
                className="shrink-0 text-mute opacity-70 hover:text-danger focus:opacity-100 md:opacity-0 md:group-hover:opacity-100"
              >
                <Trash2 size={13} />
              </button>
            )}
          </div>
        ))}
      </div>
    </>
  );

  return (
    <div className="relative flex h-full">
      {dragging && (
        <div className="pointer-events-none absolute inset-3 z-30 grid place-items-center rounded-xl border-2 border-dashed border-ember/60 bg-ink/85 text-[15px] font-medium text-fg">
          Solte para anexar
        </div>
      )}

      {/* Mobile / narrow history overlay */}
      {historyOpen && (
        <div role="dialog" aria-label="Histórico de conversas" className="fixed inset-0 z-30 flex md:hidden">
          <button aria-label="Fechar conversas" onClick={() => setHistoryOpen(false)} className="fixed inset-0 bg-black/60" />
          <aside className="ui-drawer-left relative z-10 flex w-64 flex-col border-r border-line bg-panel">{sidebarContent}</aside>
        </div>
      )}

      {/* Desktop persistent conversation sidebar */}
      <aside className="hidden w-56 shrink-0 flex-col border-r border-line bg-panel/40 md:flex lg:w-60">{sidebarContent}</aside>

      <div className="flex min-w-0 flex-1 flex-col">
        <header className="flex flex-wrap items-center gap-2 border-b border-line px-4 py-3 sm:px-6">
          <button
            onClick={() => setHistoryOpen(true)}
            aria-label="Abrir histórico de conversas"
            className="inline-flex items-center gap-1.5 rounded-md border border-line px-2 py-1 text-[12px] text-mute hover:bg-raised hover:text-fg md:hidden"
          >
            <History size={13} /> Conversas
          </button>
          <span className="hidden text-[12px] text-mute sm:inline">Modelo</span>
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
          {running && (
            <span className="text-[11px] text-mute">
              {runningCount > 1 ? `${runningCount} respostas em paralelo · ` : ""}Pare para trocar o modelo
            </span>
          )}
          {chat && (chat.has_session || chat.context_tokens > 0) && (
            <div className="ml-auto flex items-center gap-2">
              {chat.context_tokens > 0 && (
                <span
                  title={`Contexto do modelo: ${formatTokens(chat.context_tokens)} de ${formatTokens(contextWindow)} tokens (${contextPct}%)`}
                  className={`font-mono text-[11px] tabular-nums ${heavyContext ? "text-ember" : "text-mute"}`}
                >
                  {formatTokens(chat.context_tokens)} / {formatTokens(contextWindow)} ({contextPct}%)
                  {heavyContext ? " · contexto cheio" : ""}
                </span>
              )}
              <button
                type="button"
                disabled={running || compacting}
                onClick={() => void compact()}
                title="Compactar contexto: inicia nova sessão leve mantendo o histórico recente de texto (remove anexos pesados antigos e acelera as respostas)"
                className={`ui-press inline-flex items-center gap-1.5 rounded-md border px-2 py-1 text-[12px] disabled:opacity-40 ${
                  heavyContext
                    ? "border-ember/60 bg-ember/15 font-medium text-fg hover:bg-ember/25"
                    : "border-line text-mute hover:bg-raised hover:text-fg"
                }`}
              >
                {compacting ? <Loader2 size={12} className="animate-spin" /> : <Minimize2 size={12} />}
                Compactar
              </button>
            </div>
          )}
        </header>

        <div
          ref={scrollBoxRef}
          onScroll={() => {
            const el = scrollBoxRef.current;
            if (!el) return;
            stickToBottomRef.current = el.scrollHeight - el.scrollTop - el.clientHeight < 120;
          }}
          className="flex-1 overflow-y-auto px-4 py-5 sm:px-6 sm:py-6"
        >
          <div className="mx-auto flex max-w-3xl flex-col gap-5">
            {list.length === 0 && (
              <div className="mt-8 flex flex-col items-center gap-4 sm:mt-16">
                <span className="grid size-10 place-items-center rounded-xl bg-panel ring-1 ring-line">
                  <MessageSquare size={18} className="text-ember" />
                </span>
                <p className="max-w-lg text-center text-[13px] leading-relaxed text-mute">
                  O agente vê o status do Hub, caça ideias virais recentes, cria moldes, playlists e vídeos, agenda uploads e lê arquivos.
                  <br />
                  Você pode trocar de conversa ou de tela enquanto ele trabalha.
                </p>
                <div className="grid w-full grid-cols-1 gap-2 sm:grid-cols-2">
                  {SUGGESTIONS.map((s) => (
                    <button
                      key={s}
                      onClick={() => send(s)}
                      className="rounded-lg border border-line bg-panel px-3.5 py-2.5 text-left text-[13px] text-fg/85 transition-colors hover:border-ember/40 hover:bg-raised/60"
                    >
                      {s}
                    </button>
                  ))}
                </div>
              </div>
            )}
            {list.map((m) =>
              m.role === "user" ? (
                <div key={m.id} className="flex max-w-[92%] flex-col items-end gap-1.5 self-end sm:max-w-[80%]">
                  {m.files.length > 0 && (
                    <div className="flex flex-wrap justify-end gap-1">
                      {m.files.map((f) => (
                        <FileChip key={f} path={f} />
                      ))}
                    </div>
                  )}
                  <div
                    className={`break-words whitespace-pre-wrap rounded-lg px-3.5 py-2 text-[14px] select-text ${
                      m.queued ? "border border-dashed border-line text-fg/70" : "bg-raised text-fg"
                    }`}
                  >
                    {m.text}
                  </div>
                  {m.queued && (
                    <span className="flex items-center gap-1.5 text-[11px] text-mute">
                      Na fila: a IA lê quando terminar a resposta atual
                      <button onClick={() => invoke("chat_unqueue", { messageId: m.id })} aria-label="Tirar da fila" className="hover:text-fg">
                        <X size={12} />
                      </button>
                    </span>
                  )}
                </div>
              ) : (
                <div key={m.id} className="flex min-w-0 flex-col gap-2">
                  <ActivityPanel
                    msg={m}
                    live={m.running}
                    onStop={() => current != null && void invoke("chat_stop", { id: current, aiId: m.id })}
                  />
                  {m.text && <Markdown text={m.text} />}
                  {m.error === "Interrompido" ? (
                    <span className="text-[12px] text-mute">Interrompido por você</span>
                  ) : (
                    m.error && (
                      <div className="break-words rounded-md border border-danger/35 bg-danger/10 px-3 py-2 text-[13px] text-danger select-text">
                        {m.error}
                      </div>
                    )
                  )}
                </div>
              ),
            )}
            <div ref={bottom} />
          </div>
        </div>

        <div className="px-4 pb-4 sm:px-6 sm:pb-5">
          <div className="relative mx-auto max-w-3xl">
            {slashOpen && (
              <div
                role="listbox"
                aria-label="Comandos slash"
                className="absolute right-0 bottom-full left-0 z-20 mb-2 overflow-hidden rounded-xl border border-line bg-panel shadow-2xl"
              >
                <div ref={slashListRef} className="max-h-64 overflow-y-auto p-1.5">
                  {filteredSlash.length > 0 ? (
                    filteredSlash.map((cmd, idx) => {
                      const active = idx === slashIdx;
                      return (
                        <button
                          key={`${cmd.category}-${cmd.name}`}
                          type="button"
                          role="option"
                          aria-selected={active}
                          data-slash-idx={idx}
                          onMouseEnter={() => setSlashIdx(idx)}
                          onMouseDown={(e) => {
                            e.preventDefault();
                            pickSlash(cmd);
                          }}
                          className={`flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left transition-colors ${
                            active ? "bg-raised text-fg" : "text-fg/85 hover:bg-raised/60"
                          }`}
                        >
                          <div className="min-w-0 flex-1">
                            <div className="flex items-center gap-2">
                              <span className="font-mono text-[13px] font-medium text-fg">/{cmd.name}</span>
                              {cmd.hint && <span className="truncate font-mono text-[11.5px] text-mute">{cmd.hint}</span>}
                            </div>
                            <p className="truncate text-[12px] text-mute">{cmd.description}</p>
                          </div>
                          <span
                            className={`shrink-0 rounded px-1.5 py-0.5 font-mono text-[10px] ${
                              cmd.category === "Dark Hub"
                                ? "bg-ember/15 text-ember"
                                : cmd.category === "CLI"
                                  ? "bg-ink text-fg/80 ring-1 ring-line"
                                  : "bg-ink text-mute"
                            }`}
                          >
                            {cmd.category}
                          </span>
                        </button>
                      );
                    })
                  ) : (
                    <div className="px-3 py-2.5 text-[12.5px] text-mute">
                      Nenhum comando encontrado — pressione <kbd className="rounded bg-raised px-1 py-0.5 font-mono text-[11px] text-fg">Enter</kbd> para enviar <span className="font-mono text-fg">{input}</span> direto ao agente.
                    </div>
                  )}
                </div>
                <div className="flex items-center justify-between border-t border-line bg-ink/50 px-3 py-1.5 font-mono text-[10.5px] text-mute">
                  <span>↑↓ navegar · Tab completar · Enter usar · Esc fechar</span>
                  {slashCommands.data && <span>{filteredSlash.length} comandos</span>}
                </div>
              </div>
            )}

            <div className="rounded-xl border border-line bg-panel p-2 transition-colors focus-within:border-ember/50">
              {(files.length > 0 || pasting) && (
                <div className="mb-1.5 flex flex-wrap items-center gap-1.5 px-1">
                  {files.map((f) => (
                    <FileChip key={f} path={f} onRemove={() => setFiles(files.filter((x) => x !== f))} />
                  ))}
                  {pasting && (
                    <span className="inline-flex items-center gap-1.5 rounded-md bg-raised px-2 py-1 text-[12px] text-mute">
                      <Loader2 size={12} className="animate-spin text-ember" /> Colando imagem…
                    </span>
                  )}
                </div>
              )}
              {pasteError && <p className="mb-1.5 px-2 text-[12px] text-danger">{pasteError}</p>}
              {notice && (
                <div className="mb-1.5 flex items-center justify-between gap-2 rounded-md bg-raised/70 px-2.5 py-1 text-[12px] text-mute">
                  <span>{notice}</span>
                  <button type="button" onClick={() => setNotice(null)} aria-label="Fechar aviso" className="hover:text-fg">
                    <X size={12} />
                  </button>
                </div>
              )}
              <div className="flex items-end gap-1.5">
                <button
                  type="button"
                  onClick={attach}
                  aria-label="Anexar arquivos"
                  title="Anexar arquivos"
                  className="grid size-8 shrink-0 place-items-center rounded-lg text-mute hover:bg-raised hover:text-fg"
                >
                  <Paperclip size={16} />
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setSlashDismissed(null);
                    setInput((cur) => (cur.startsWith("/") ? cur : "/"));
                    window.requestAnimationFrame(() => inputRef.current?.focus());
                  }}
                  aria-label="Comandos slash"
                  title="Abrir comandos (/)"
                  className={`grid size-8 shrink-0 place-items-center rounded-lg hover:bg-raised hover:text-fg ${
                    slashOpen ? "bg-raised text-ember" : "text-mute"
                  }`}
                >
                  <Slash size={15} />
                </button>
                <textarea
                  ref={inputRef}
                  value={input}
                  onChange={(e) => {
                    setInput(e.target.value);
                    if (slashDismissed !== null) setSlashDismissed(null);
                  }}
                  onPaste={handlePaste}
                  onKeyDown={(e) => {
                    if (slashOpen) {
                      if (e.key === "Escape") {
                        e.preventDefault();
                        setSlashDismissed(input);
                        return;
                      }
                      if (filteredSlash.length > 0) {
                        if (e.key === "ArrowDown") {
                          e.preventDefault();
                          setSlashIdx((i) => (i + 1) % filteredSlash.length);
                          return;
                        }
                        if (e.key === "ArrowUp") {
                          e.preventDefault();
                          setSlashIdx((i) => (i - 1 + filteredSlash.length) % filteredSlash.length);
                          return;
                        }
                        if (e.key === "Tab") {
                          e.preventDefault();
                          pickSlash(filteredSlash[slashIdx] ?? filteredSlash[0], true);
                          return;
                        }
                        if (e.key === "Enter" && !e.shiftKey) {
                          e.preventDefault();
                          pickSlash(filteredSlash[slashIdx] ?? filteredSlash[0]);
                          return;
                        }
                      }
                    }
                    if (e.key === "Enter" && !e.shiftKey) {
                      e.preventDefault();
                      void send();
                    }
                  }}
                  rows={Math.min(8, input.split("\n").length)}
                  placeholder={
                    running
                      ? "A IA está trabalhando — envie outra mensagem para conversar em paralelo ou digite / para comandos…"
                      : "Pergunte, digite / para comandos, cole imagens (Ctrl+V) ou arraste arquivos…"
                  }
                  className="min-w-0 flex-1 resize-none bg-transparent px-2 py-1.5 text-[14px] text-fg outline-none placeholder:text-mute/85"
                />
                {running && (
                  <button
                    type="button"
                    onClick={() => invoke("chat_stop", { id: current })}
                    aria-label={runningCount > 1 ? "Parar todas as respostas" : "Parar resposta"}
                    title={runningCount > 1 ? "Parar todas as respostas em andamento" : "Parar resposta"}
                    className="ui-press grid size-8 shrink-0 place-items-center rounded-lg border border-line text-fg hover:bg-raised"
                  >
                    <Square size={13} fill="currentColor" />
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => void send()}
                  disabled={(!input.trim() && files.length === 0) || pasting}
                  aria-label={running ? "Enviar em paralelo" : "Enviar"}
                  title={running ? "Enviar agora em paralelo" : "Enviar"}
                  className="ui-press grid size-8 shrink-0 place-items-center rounded-lg bg-fg text-ink hover:bg-white disabled:opacity-30"
                >
                  <ArrowUp size={16} strokeWidth={2.5} />
                </button>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

/// Native-style live activity card: shows real-time phase, elapsed time, step timeline, thinking,
/// CLI logs and explicit stall detection while working; collapses automatically once finished.
function ActivityPanel({ msg, live, onStop }: { msg: Msg; live: boolean; onStop: () => void }) {
  const [userToggled, setUserToggled] = useState<boolean | null>(null);
  const [now, setNow] = useState(() => Date.now());
  const thoughtEnd = useRef<HTMLDivElement>(null);

  // Reset manual toggle when a turn transitions between live and finished.
  useEffect(() => {
    setUserToggled(null);
  }, [live]);

  // Tick elapsed & inactivity timers every second while the agent is working.
  useEffect(() => {
    if (!live) return;
    setNow(Date.now());
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [live]);

  useEffect(() => {
    if (live && msg.thinking) thoughtEnd.current?.scrollIntoView({ block: "end" });
  }, [live, msg.thinking]);

  const hasLog = live && !!msg.last_log;
  const elapsedSec = live && msg.started_at ? Math.max(0, (now - msg.started_at) / 1000) : null;
  const lastBeat = msg.last_activity_at ?? msg.started_at;
  const idleSec = live && lastBeat ? Math.max(0, (now - lastBeat) / 1000) : 0;
  const stalled = live && idleSec >= 90;
  const quiet = live && idleSec >= 30 && !stalled;

  const hasDetails = msg.steps.length > 0 || msg.thinking.trim().length > 0 || hasLog || quiet || stalled;
  if (!live && !hasDetails) return null;

  const expanded = userToggled ?? live;
  const liveLabel =
    msg.status ||
    (msg.text
      ? "Escrevendo resposta…"
      : msg.steps.length > 0
        ? `${msg.steps[msg.steps.length - 1].label}…`
        : "Analisando pedido…");

  const doneSummary =
    msg.steps.length > 0
      ? `${msg.steps.length} ${msg.steps.length === 1 ? "etapa executada" : "etapas executadas"}`
      : "Raciocínio";

  return (
    <div className={`max-w-[68ch] rounded-lg border bg-panel ${stalled ? "border-ember/60" : "border-line"}`}>
      <div className="flex items-center">
        <button
          type="button"
          onClick={() => hasDetails && setUserToggled(!expanded)}
          aria-expanded={hasDetails ? expanded : undefined}
          className={`flex min-w-0 flex-1 items-center gap-2 px-3 py-2 text-left text-[12.5px] ${
            hasDetails ? "cursor-pointer hover:bg-raised/40" : "cursor-default"
          }`}
        >
          {live ? (
            <Loader2 size={13} className="shrink-0 animate-spin text-ember" />
          ) : (
            <Check size={13} strokeWidth={2.5} className="shrink-0 text-success" />
          )}
          <span className={`min-w-0 flex-1 truncate ${live ? "font-medium text-fg" : "text-mute"}`}>
            {live ? liveLabel : doneSummary}
          </span>
          {elapsedSec != null && (
            <span className="shrink-0 font-mono text-[11px] text-mute tabular-nums">{formatElapsed(elapsedSec)}</span>
          )}
          {hasDetails && (
            <span className="shrink-0 text-mute">{expanded ? <ChevronDown size={13} /> : <ChevronRight size={13} />}</span>
          )}
        </button>
        {live && (
          <button
            type="button"
            onClick={onStop}
            aria-label="Parar esta resposta"
            title="Parar esta resposta"
            className="ui-press mr-2 inline-flex shrink-0 items-center gap-1 rounded border border-line px-2 py-1 text-[11px] text-mute hover:bg-raised hover:text-fg"
          >
            <Square size={9} fill="currentColor" />
            Parar
          </button>
        )}
      </div>

      {expanded && hasDetails && (
        <div className="space-y-2 border-t border-line px-3 py-2.5">
          {msg.steps.length > 0 && (
            <ul className="space-y-1.5">
              {msg.steps.map((st, idx) => (
                <li key={`${st.key}-${idx}`} className="flex items-start gap-2 text-[12.5px]">
                  <span className="mt-0.5 shrink-0">
                    {st.state === "running" ? (
                      <Loader2 size={12} className="animate-spin text-ember" />
                    ) : st.state === "error" ? (
                      <X size={12} strokeWidth={2.5} className="text-danger" />
                    ) : (
                      <Check size={12} strokeWidth={2.5} className="text-success" />
                    )}
                  </span>
                  <div className="min-w-0 flex-1 leading-snug">
                    <span className={st.state === "running" ? "font-medium text-fg" : "text-fg/80"}>{st.label}</span>
                    {st.detail && (
                      <span className="ml-1.5 break-all font-mono text-[11.5px] text-mute">· {st.detail}</span>
                    )}
                  </div>
                </li>
              ))}
            </ul>
          )}

          {msg.thinking.trim() && (
            <div className="max-h-36 overflow-y-auto rounded-md bg-ink px-2.5 py-2 text-[12px] leading-relaxed text-mute whitespace-pre-wrap select-text">
              {msg.thinking.trim()}
              <div ref={thoughtEnd} />
            </div>
          )}

          {hasLog && (
            <div className="truncate rounded-md bg-ink px-2.5 py-1.5 font-mono text-[11px] text-mute select-text" title={msg.last_log ?? undefined}>
              CLI: {msg.last_log}
            </div>
          )}

          {quiet && (
            <p className="font-mono text-[11px] text-mute tabular-nums">
              Último sinal do agente há {formatElapsed(idleSec)} — aguardando etapa em andamento…
            </p>
          )}

          {stalled && (
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-ember/40 bg-ember/10 px-2.5 py-2 text-[12px] text-fg">
              <span>Sem retorno do agente há {formatElapsed(idleSec)}. Pode estar numa etapa longa — você pode perguntar em paralelo ou parar este turno.</span>
              <button
                type="button"
                onClick={onStop}
                className="ui-press rounded border border-line bg-panel px-2.5 py-1 text-[11.5px] font-medium text-fg hover:bg-raised"
              >
                Parar resposta
              </button>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

function FileChip({ path, onRemove }: { path: string; onRemove?: () => void }) {
  const [imgFailed, setImgFailed] = useState(false);
  const showThumb = isImagePath(path) && !imgFailed;

  if (showThumb) {
    return (
      <span title={path} className="group relative inline-flex overflow-hidden rounded-md border border-line bg-raised">
        <img
          src={fileUrl(path)}
          alt={baseName(path)}
          onError={() => setImgFailed(true)}
          className="h-14 w-20 object-cover"
        />
        {onRemove && (
          <button
            type="button"
            onClick={onRemove}
            aria-label={`Remover ${baseName(path)}`}
            className="absolute top-1 right-1 grid size-5 place-items-center rounded-full bg-ink/85 text-fg/90 hover:bg-ink hover:text-fg"
          >
            <X size={11} />
          </button>
        )}
      </span>
    );
  }

  return (
    <span title={path} className="flex max-w-56 items-center gap-1 rounded-md bg-raised px-2 py-0.5 text-[12px] text-fg/85">
      <FileText size={12} className="shrink-0 text-mute" />
      <span className="truncate">{baseName(path)}</span>
      {onRemove && (
        <button type="button" onClick={onRemove} aria-label={`Remover ${baseName(path)}`} className="text-mute hover:text-fg">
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
      blocks.push(
        <pre key={i} className="my-1.5 overflow-x-auto rounded-md border border-line bg-panel p-3 font-mono text-[12px] text-fg/90">
          {code.join("\n")}
        </pre>,
      );
    } else if (/^#{1,4} /.test(line)) {
      blocks.push(
        <p key={i} className="mt-2 text-[14.5px] font-semibold text-fg">
          {inline(line.replace(/^#+ /, ""))}
        </p>,
      );
    } else if (/^\s*([-*]|\d+\.) /.test(line)) {
      const m = line.match(/^(\s*)([-*]|\d+\.) (.*)$/)!;
      blocks.push(
        <div key={i} className="flex gap-2" style={{ paddingLeft: m[1].length * 8 }}>
          <span className="shrink-0 text-mute">{/\d/.test(m[2]) ? m[2] : "•"}</span>
          <span className="min-w-0 break-words">{inline(m[3])}</span>
        </div>,
      );
    } else if (line.trim() === "") {
      blocks.push(<div key={i} className="h-2" />);
    } else {
      blocks.push(
        <p key={i} className="break-words">
          {inline(line)}
        </p>,
      );
    }
  }
  return <div className="min-w-0 max-w-[68ch] text-[14px] leading-relaxed text-fg/95 select-text">{blocks}</div>;
}

function inline(s: string): ReactNode {
  return s.split(/(\*\*[^*]+\*\*|`[^`]+`)/g).map((part, i) =>
    part.startsWith("**") && part.endsWith("**") ? (
      <strong key={i} className="font-semibold text-fg">
        {part.slice(2, -2)}
      </strong>
    ) : part.startsWith("`") && part.endsWith("`") ? (
      <code key={i} className="rounded bg-raised px-1.5 py-0.5 font-mono text-[12px] text-fg">
        {part.slice(1, -1)}
      </code>
    ) : (
      <Fragment key={i}>{part}</Fragment>
    ),
  );
}
