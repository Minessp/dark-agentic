import { invoke } from "@tauri-apps/api/core";
import { useQuery } from "@tanstack/react-query";
import { Check, ChevronDown, RefreshCw, Workflow } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { ToolStatus } from "./pages/Config";

export type Provider = "antigravity" | "claude" | "codex";
export const PROVIDER_LABEL: Record<Provider, string> = { antigravity: "Antigravity", claude: "Claude Code", codex: "ChatGPT (Codex)" };
const PROVIDERS: Provider[] = ["antigravity", "claude", "codex"];
const EFFORT_LABEL: Record<string, string> = { low: "Baixo", medium: "Médio", high: "Alto", xhigh: "Muito alto", max: "Máximo" };

type ModelOption = { id: string; label: string; efforts: string[]; orchestrator: boolean };
type Models = { models: ModelOption[]; default_efforts: string[] };

/** Read from the CLI itself, so the list follows each service's updates. */
const useModels = (provider: Provider) =>
  useQuery({ queryKey: ["models", provider], queryFn: () => invoke<Models>("list_models", { provider }), staleTime: 5 * 60_000 });

/** `model` travels as `id`, `id@effort` or `@effort`; empty = the CLI's own default. */
const splitModel = (m: string) => {
  const [id, effort = ""] = m.split("@");
  return { id, effort };
};
const joinModel = (id: string, effort: string) => (effort ? `${id}@${effort}` : id);

export function ModelPicker({ provider, model, onChange, disabled, label }: {
  provider: Provider;
  model: string;
  onChange: (provider: Provider, model: string) => void;
  disabled?: boolean;
  label: string;
}) {
  const [open, setOpen] = useState(false);
  const [tab, setTab] = useState(provider);
  const [pos, setPos] = useState<{ top: number; left: number; width: number; origin: string } | null>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);

  const tools = useQuery({ queryKey: ["tools"], queryFn: () => invoke<ToolStatus[]>("detect_tools") });
  const ready = (tools.data ?? []).filter((t) => t.kind === "ai" && t.path && t.logged_in).map((t) => t.id);
  const current = useModels(provider);
  const list = useModels(tab);
  const { id, effort } = splitModel(model);

  useEffect(() => setTab(provider), [provider, open]);

  // Fixed positioning escapes overflow containers and clamps inside the viewport.
  useLayoutEffect(() => {
    if (!open) return;
    const place = () => {
      const r = trigger.current?.getBoundingClientRect();
      if (!r) return;
      const pad = 12;
      const width = Math.min(440, window.innerWidth - pad * 2);
      const left = Math.max(pad, Math.min(r.left, window.innerWidth - width - pad));
      const spaceBelow = window.innerHeight - r.bottom - pad;
      const preferAbove = spaceBelow < 260 && r.top > spaceBelow;
      const top = preferAbove ? Math.max(pad, r.top - 360) : r.bottom + 6;
      const originX = Math.max(12, Math.min(r.left - left + r.width / 2, width - 12));
      setPos({ top, left, width, origin: `${originX}px ${preferAbove ? "100%" : "0%"}` });
    };
    place();
    window.addEventListener("resize", place);
    window.addEventListener("scroll", place, true);
    return () => {
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
    };
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent | KeyboardEvent) => {
      if (e instanceof KeyboardEvent) {
        if (e.key === "Escape") setOpen(false);
      } else {
        const target = e.target as Node;
        if (!trigger.current?.contains(target) && !panel.current?.contains(target)) setOpen(false);
      }
    };
    document.addEventListener("mousedown", close);
    document.addEventListener("keydown", close);
    return () => {
      document.removeEventListener("mousedown", close);
      document.removeEventListener("keydown", close);
    };
  }, [open]);

  const chosen = current.data?.models.find((m) => m.id === id);
  const summary = [PROVIDER_LABEL[provider], chosen?.label ?? (id || "modelo padrão"), effort && `esforço ${EFFORT_LABEL[effort]?.toLowerCase() ?? effort}`].filter(Boolean).join(" · ");

  // Effort options of what is selected in the open tab.
  const sameTab = tab === provider;
  const selected = sameTab ? list.data?.models.find((m) => m.id === id) : undefined;
  const efforts = sameTab ? (id ? (selected?.efforts ?? []) : (list.data?.default_efforts ?? [])) : [];

  const pick = (p: Provider, newId: string, efforts: string[]) => {
    const keep = p === provider && efforts.includes(effort) ? effort : "";
    onChange(p, joinModel(newId, keep));
  };

  const orchestrators = list.data?.models.filter((m) => m.orchestrator) ?? [];
  const plain = list.data?.models.filter((m) => !m.orchestrator) ?? [];
  const off = !ready.includes(tab);

  const row = (m: { id: string; label: string; efforts: string[]; orchestrator?: boolean }) => {
    const active = sameTab && m.id === id;
    return (
      <button
        key={m.id || "default"}
        disabled={off}
        onClick={() => pick(tab, m.id, m.efforts)}
        className={`flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-[13px] transition-colors disabled:opacity-40 ${
          active ? "bg-raised text-fg" : "text-fg/85 hover:bg-raised/60"
        }`}
      >
        <span className="flex-1 truncate">{m.label}</span>
        {m.efforts.length > 0 && <span className="shrink-0 font-mono text-[11px] text-mute tabular-nums">{m.efforts.length} níveis</span>}
        {active && <Check size={14} className="shrink-0 text-ember" />}
      </button>
    );
  };

  return (
    <div className="relative max-w-full">
      <button
        ref={trigger}
        aria-label={label}
        aria-expanded={open}
        aria-haspopup="dialog"
        disabled={disabled}
        onClick={() => setOpen((o) => !o)}
        className="ui-press flex max-w-full min-w-0 items-center gap-1.5 rounded-md border border-line bg-ink px-2.5 py-1 text-[12px] text-fg/90 hover:border-mute/50 disabled:opacity-50 sm:max-w-96"
      >
        <span className="truncate">{summary}</span>
        <ChevronDown size={13} className="shrink-0 text-mute" />
      </button>

      {open && pos && (
        <div
          ref={panel}
          role="dialog"
          aria-label={label}
          style={{ top: pos.top, left: pos.left, width: pos.width, transformOrigin: pos.origin }}
          className="ui-popover fixed z-50 rounded-lg border border-line bg-panel p-2"
        >
          <div role="tablist" className="mb-2 grid grid-cols-3 gap-1 rounded-md bg-ink p-0.5">
            {PROVIDERS.map((p) => (
              <button
                key={p}
                role="tab"
                aria-selected={p === tab}
                onClick={() => setTab(p)}
                className={`truncate rounded px-2 py-1 text-[12px] transition-colors ${
                  p === tab ? "bg-raised font-medium text-fg" : "text-mute hover:text-fg"
                }`}
                title={`${PROVIDER_LABEL[p]}${!ready.includes(p) ? " (sem login)" : ""}`}
              >
                {PROVIDER_LABEL[p]}
                {!ready.includes(p) && <span className="ml-1 hidden text-[10px] text-mute sm:inline">(off)</span>}
              </button>
            ))}
          </div>

          {off && <p className="px-2 pb-2 text-[12px] text-mute">Faça login neste serviço em Config para usá-lo.</p>}

          <div className="max-h-72 overflow-y-auto">
            {row({ id: "", label: "Modelo padrão do CLI", efforts: list.data?.default_efforts ?? [] })}
            {list.isLoading && <p className="px-2 py-1.5 text-[12px] text-mute">Lendo modelos do CLI…</p>}
            {orchestrators.length > 0 && (
              <>
                <p className="mt-2 flex items-center gap-1.5 px-2 text-[11.5px] font-medium text-mute">
                  <Workflow size={12} /> Orquestradores
                </p>
                {orchestrators.map(row)}
              </>
            )}
            {plain.length > 0 && <p className="mt-2 px-2 text-[11.5px] font-medium text-mute">Modelos</p>}
            {plain.map(row)}
          </div>

          {sameTab && selected?.orchestrator && (
            <p className="mt-2 rounded-md bg-ink px-2 py-1.5 text-[11.5px] leading-relaxed text-mute">
              O executor deste orquestrador é o que está escolhido no próprio Antigravity (comando <code className="font-mono">/model</code> no terminal <code className="font-mono">agy</code>).
              O CLI não permite trocar o executor por conversa, então o Hub usa exatamente a mesma escolha.
            </p>
          )}

          {efforts.length > 0 && (
            <div className="mt-2 border-t border-line pt-2">
              <p className="mb-1.5 px-2 text-[11.5px] font-medium text-mute">Esforço de raciocínio</p>
              <div className="flex flex-wrap gap-1 px-1">
                {["", ...efforts].map((e) => (
                  <button
                    key={e || "default"}
                    onClick={() => onChange(provider, joinModel(id, e))}
                    className={`ui-press rounded-md border px-2.5 py-1 text-[12px] ${
                      e === effort ? "border-ember/60 bg-ember/12 text-fg" : "border-line text-mute hover:text-fg"
                    }`}
                  >
                    {e ? (EFFORT_LABEL[e] ?? e) : "Padrão"}
                  </button>
                ))}
              </div>
            </div>
          )}

          <div className="mt-2 flex items-center justify-between gap-2 border-t border-line px-2 pt-2 text-[11px] text-mute">
            <span className="truncate">Lista lida do próprio CLI: acompanha as atualizações do serviço.</span>
            <button onClick={() => list.refetch()} aria-label="Recarregar modelos" className="shrink-0 hover:text-fg">
              <RefreshCw size={12} className={list.isFetching ? "animate-spin" : ""} />
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
