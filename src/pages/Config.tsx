import { invoke } from "@tauri-apps/api/core";
import { useQuery } from "@tanstack/react-query";
import { Check, Copy, RefreshCw, X } from "lucide-react";

export type ToolStatus = {
  id: string;
  label: string;
  kind: "ai" | "media";
  path: string | null;
  version: string | null;
  logged_in: boolean | null;
  install_hint: string;
  login_hint: string | null;
};

export default function Config() {
  const { data, isFetching, refetch } = useQuery({
    queryKey: ["tools"],
    queryFn: () => invoke<ToolStatus[]>("detect_tools"),
  });

  return (
    <div className="mx-auto max-w-4xl px-8 py-8">
      <header className="mb-8 flex items-end justify-between">
        <div>
          <h1 className="text-xl font-semibold tracking-tight">Configuração</h1>
          <p className="mt-1 text-[13px] text-mute">
            A IA roda pelos CLIs oficiais, logados no seu plano. Nenhuma chave de API.
          </p>
        </div>
        <button
          onClick={() => refetch()}
          disabled={isFetching}
          className="flex items-center gap-2 rounded-md border border-line px-3 py-1.5 text-[13px] text-mute hover:text-white disabled:opacity-50"
        >
          <RefreshCw size={14} className={isFetching ? "animate-spin" : ""} /> Verificar
        </button>
      </header>
      <Section title="IA por assinatura" tools={data?.filter((t) => t.kind === "ai")} loading={!data} />
      <Section title="Mídia" tools={data?.filter((t) => t.kind === "media")} loading={!data} />
    </div>
  );
}

function Section({ title, tools, loading }: { title: string; tools?: ToolStatus[]; loading: boolean }) {
  return (
    <section className="mb-8">
      <h2 className="mb-2 text-[12px] font-medium text-mute">{title}</h2>
      <div className="divide-y divide-line overflow-hidden rounded-lg border border-line bg-panel">
        {loading && <div className="px-4 py-3 text-[13px] text-mute">Verificando…</div>}
        {tools?.map((t) => <Row key={t.id} t={t} />)}
      </div>
    </section>
  );
}

function Row({ t }: { t: ToolStatus }) {
  const installed = t.path !== null;
  const ready = installed && t.logged_in !== false;
  const hint = !installed ? t.install_hint : t.logged_in === false ? t.login_hint : null;

  return (
    <div className="flex items-center gap-3 px-4 py-3">
      <span className={`grid size-5 place-items-center rounded-full ${ready ? "bg-emerald-500/15 text-emerald-400" : "bg-ember/15 text-ember"}`}>
        {ready ? <Check size={12} strokeWidth={3} /> : <X size={12} strokeWidth={3} />}
      </span>
      <div className="min-w-0 flex-1">
        <div className="text-[13px] font-medium">{t.label}</div>
        <div className="truncate font-mono text-[11px] text-mute" title={t.path ?? undefined}>
          {installed ? t.version ?? t.path : "não encontrado"}
        </div>
      </div>
      {installed && t.logged_in !== null && (
        <span className={`text-[12px] ${t.logged_in ? "text-emerald-400" : "text-ember"}`}>
          {t.logged_in ? "logado" : "sem login"}
        </span>
      )}
      {hint && (
        <button
          onClick={() => navigator.clipboard.writeText(hint)}
          title="Copiar"
          className="flex max-w-sm items-center gap-1.5 truncate rounded bg-raised px-2 py-1 font-mono text-[11px] text-mute hover:text-white"
        >
          <Copy size={11} className="shrink-0" /> <span className="truncate">{hint}</span>
        </button>
      )}
    </div>
  );
}
