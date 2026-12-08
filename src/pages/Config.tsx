import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Check, Copy, ExternalLink, RefreshCw, X } from "lucide-react";
import { useEffect, useState } from "react";
import { Button, input } from "../ui";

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

type Settings = {
  google_client_id: string;
  default_llm: "antigravity" | "claude" | "codex";
  default_model: string;
  has_google_client_secret: boolean;
  has_pexels_key: boolean;
  has_pixabay_key: boolean;
};

export const useSettings = () => useQuery({ queryKey: ["settings"], queryFn: () => invoke<Settings>("get_settings") });
export const useModels = (provider: string) =>
  useQuery({ queryKey: ["models", provider], queryFn: () => invoke<[string, string][]>("list_models", { provider }), staleTime: Infinity });

export default function Config() {
  const tools = useQuery({ queryKey: ["tools"], queryFn: () => invoke<ToolStatus[]>("detect_tools") });

  return (
    <div className="mx-auto max-w-4xl px-8 py-8">
      <header className="mb-8 flex items-end justify-between">
        <div>
          <h1 className="text-xl font-semibold tracking-tight">Configuração</h1>
          <p className="mt-1 text-[13px] text-mute">A IA roda pelos CLIs oficiais, logados no seu plano. Nenhuma chave de API de IA.</p>
        </div>
        <Button onClick={() => tools.refetch()} busy={tools.isFetching}>
          <RefreshCw size={14} /> Verificar
        </Button>
      </header>
      <Section title="IA por assinatura" tools={tools.data?.filter((t) => t.kind === "ai")} loading={!tools.data} />
      <AiDefault ready={(tools.data ?? []).filter((t) => t.kind === "ai" && t.path && t.logged_in).map((t) => t.id)} />
      <Section title="Mídia" tools={tools.data?.filter((t) => t.kind === "media")} loading={!tools.data} />
      <Keys />
      <GoogleGuide />
    </div>
  );
}

function AiDefault({ ready }: { ready: string[] }) {
  const qc = useQueryClient();
  const settings = useSettings();
  const provider = settings.data?.default_llm ?? "antigravity";
  const models = useModels(provider);
  const save = useMutation({
    mutationFn: ({ key, value }: { key: string; value: string }) => invoke("save_setting", { key, value }),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["settings"] }),
  });

  return (
    <section className="mb-8">
      <h2 className="mb-2 text-[12px] font-medium text-mute">IA usada na produção (roteiros, identidade de canal)</h2>
      <div className="grid grid-cols-2 gap-3 rounded-lg border border-line bg-panel p-4">
        <label className="flex flex-col gap-1.5 text-[12px] text-mute">
          Provedor
          <select
            className={input}
            value={provider}
            onChange={(e) => {
              save.mutate({ key: "default_llm", value: e.target.value });
              save.mutate({ key: "default_model", value: "" });
            }}
          >
            <option value="antigravity">Antigravity (Gemini, Claude, GPT){ready.includes("antigravity") ? "" : ": sem login"}</option>
            <option value="claude">Claude Code{ready.includes("claude") ? "" : ": sem login"}</option>
            <option value="codex">Codex / ChatGPT{ready.includes("codex") ? "" : ": sem login"}</option>
          </select>
        </label>
        <label className="flex flex-col gap-1.5 text-[12px] text-mute">
          Modelo
          {models.data?.length ? (
            <select className={input} value={settings.data?.default_model ?? ""} onChange={(e) => save.mutate({ key: "default_model", value: e.target.value })}>
              <option value="">Padrão do CLI</option>
              {models.data.map(([id, label]) => <option key={id} value={id}>{label}</option>)}
            </select>
          ) : (
            <input className={input} placeholder="Padrão do CLI" defaultValue={settings.data?.default_model} onBlur={(e) => save.mutate({ key: "default_model", value: e.target.value })} />
          )}
        </label>
      </div>
    </section>
  );
}

function Keys() {
  const qc = useQueryClient();
  const settings = useSettings();
  const [clientId, setClientId] = useState("");
  const [secret, setSecret] = useState("");
  const [pixabay, setPixabay] = useState("");
  useEffect(() => setClientId(settings.data?.google_client_id ?? ""), [settings.data?.google_client_id]);

  const save = useMutation({
    mutationFn: async () => {
      await invoke("save_setting", { key: "google_client_id", value: clientId });
      if (secret) await invoke("save_setting", { key: "google_client_secret", value: secret });
      if (pixabay) await invoke("save_setting", { key: "pixabay_key", value: pixabay });
    },
    onSuccess: () => {
      setSecret("");
      setPixabay("");
      qc.invalidateQueries({ queryKey: ["settings"] });
    },
  });
  const s = settings.data;

  return (
    <section className="mb-8">
      <h2 className="mb-2 text-[12px] font-medium text-mute">Chaves (guardadas criptografadas no Windows)</h2>
      <form onSubmit={(e) => { e.preventDefault(); save.mutate(); }} className="grid grid-cols-2 gap-3 rounded-lg border border-line bg-panel p-4">
        <label className="col-span-2 flex flex-col gap-1.5 text-[12px] text-mute">
          Google OAuth Client ID
          <input className={input} value={clientId} onChange={(e) => setClientId(e.target.value)} placeholder="xxxx.apps.googleusercontent.com" />
        </label>
        <label className="flex flex-col gap-1.5 text-[12px] text-mute">
          <span>Google Client Secret {s?.has_google_client_secret && <Saved />}</span>
          <input className={input} type="password" value={secret} onChange={(e) => setSecret(e.target.value)} placeholder={s?.has_google_client_secret ? "•••••• (deixe vazio para manter)" : "GOCSPX-…"} />
        </label>
        <label className="flex flex-col gap-1.5 text-[12px] text-mute">
          <span>Pixabay API key (grátis, opcional) {s?.has_pixabay_key && <Saved />}</span>
          <input className={input} type="password" value={pixabay} onChange={(e) => setPixabay(e.target.value)} placeholder={s?.has_pixabay_key ? "•••••• (deixe vazio para manter)" : "Sem chave: usa Wikimedia Commons"} />
        </label>
        <div className="col-span-2 flex items-center justify-between">
          <button type="button" onClick={() => openUrl("https://pixabay.com/api/docs/")} className="flex items-center gap-1 text-[12px] text-mute hover:text-white">
            Pegar chave do Pixabay (crie conta, a chave aparece na página) <ExternalLink size={11} />
          </button>
          <Button variant="primary" busy={save.isPending}>Salvar chaves</Button>
        </div>
        {save.error && <p className="col-span-2 text-[12px] text-ember">{String(save.error)}</p>}
      </form>
    </section>
  );
}

const Saved = () => <span className="ml-1 text-emerald-400">salvo</span>;

function GoogleGuide() {
  const steps = [
    ["Crie um projeto", "console.cloud.google.com → Novo projeto (ex.: Dark Hub)."],
    ["Ative as APIs", "APIs e serviços → Biblioteca: YouTube Data API v3 e YouTube Analytics API."],
    ["Tela de consentimento", "Público externo. Adicione seu e-mail como usuário de teste e depois clique em Publicar app (status Em produção), senão o login expira a cada 7 dias."],
    ["Credenciais", "Criar credenciais → ID do cliente OAuth → tipo App para computador. Copie o Client ID e o Client Secret para cima."],
    ["Uploads públicos", "Projetos novos só sobem vídeos privados até passar na auditoria da API do YouTube (formulário gratuito). Até lá, publique pelo Studio mudando para público, ou agende e libere depois da aprovação."],
  ];
  return (
    <section className="mb-8">
      <div className="mb-2 flex items-center justify-between">
        <h2 className="text-[12px] font-medium text-mute">Conectar o YouTube: configuração única (10 min)</h2>
        <button onClick={() => openUrl("https://console.cloud.google.com/apis/credentials")} className="flex items-center gap-1 text-[12px] text-mute hover:text-white">
          Abrir Google Cloud <ExternalLink size={11} />
        </button>
      </div>
      <ol className="divide-y divide-line rounded-lg border border-line bg-panel">
        {steps.map(([t, d], i) => (
          <li key={t} className="flex gap-3 px-4 py-3">
            <span className="grid size-5 shrink-0 place-items-center rounded-full bg-raised font-mono text-[11px] text-mute">{i + 1}</span>
            <div className="text-[13px]">
              <div className="font-medium">{t}</div>
              <div className="text-mute select-text">{d}</div>
            </div>
          </li>
        ))}
      </ol>
    </section>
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
        <span className={`text-[12px] ${t.logged_in ? "text-emerald-400" : "text-ember"}`}>{t.logged_in ? "logado" : "sem login"}</span>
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
