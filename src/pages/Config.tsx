import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Check, Copy, ExternalLink, RefreshCw, X } from "lucide-react";
import { useEffect, useState } from "react";
import { Button, input, SectionHeading } from "../ui";
import { ModelPicker, type Provider } from "../ModelPicker";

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
  default_llm: Provider;
  default_model: string;
  chat_auto_approve: boolean;
  has_google_client_secret: boolean;
  has_pexels_key: boolean;
  has_pixabay_key: boolean;
};

export const useSettings = () => useQuery({ queryKey: ["settings"], queryFn: () => invoke<Settings>("get_settings") });

export default function Config() {
  const qc = useQueryClient();
  const tools = useQuery({ queryKey: ["tools"], queryFn: () => invoke<ToolStatus[]>("detect_tools", { force: false }) });
  const refreshTools = useMutation({
    mutationFn: () => invoke<ToolStatus[]>("detect_tools", { force: true }),
    onSuccess: (data) => qc.setQueryData(["tools"], data),
  });

  return (
    <div className="mx-auto max-w-4xl px-4 py-6 sm:px-6 lg:px-8 lg:py-8">
      <header className="mb-8 flex flex-wrap items-end justify-between gap-3">
        <div className="min-w-0">
          <h1 className="font-display text-[22px] font-semibold tracking-[-0.025em] text-fg">Configuração</h1>
          <p className="mt-1 text-[13px] text-mute">A IA roda pelos CLIs oficiais, logados no seu plano. Nenhuma chave de API de IA.</p>
        </div>
        <Button onClick={() => refreshTools.mutate()} busy={tools.isFetching || refreshTools.isPending}>
          <RefreshCw size={14} /> Verificar
        </Button>
      </header>
      <Section title="IA por assinatura" tools={tools.data?.filter((t) => t.kind === "ai")} loading={!tools.data} />
      <AiDefault />
      <Section title="Mídia" tools={tools.data?.filter((t) => t.kind === "media")} loading={!tools.data} />
      <Keys />
      <GoogleGuide />
    </div>
  );
}

function AiDefault() {
  const qc = useQueryClient();
  const settings = useSettings();
  const save = useMutation({
    mutationFn: async ([provider, model]: [Provider, string]) => {
      await invoke("save_setting", { key: "default_llm", value: provider });
      await invoke("save_setting", { key: "default_model", value: model });
    },
    onSuccess: () => qc.invalidateQueries({ queryKey: ["settings"] }),
  });

  const toggleAutoApprove = useMutation({
    mutationFn: (enabled: boolean) => invoke("save_setting", { key: "chat_auto_approve", value: String(enabled) }),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["settings"] }),
  });

  return (
    <section className="mb-8">
      <SectionHeading className="mb-2.5">Modelos de IA</SectionHeading>
      <div className="grid grid-cols-1 gap-4 rounded-lg border border-line bg-panel p-4 text-[12px] md:grid-cols-2">
        <div className="flex min-w-0 flex-col gap-1.5">
          <span className="text-[13.5px] font-semibold text-fg">Produção (executor)</span>
          <span className="leading-relaxed text-mute">
            Escreve roteiros, títulos, descrições e a identidade dos canais quando um vídeo é produzido. Roda sozinho, em segundo plano.
          </span>
          <div className="pt-1">
            <ModelPicker
              label="Modelo da produção"
              provider={settings.data?.default_llm ?? "antigravity"}
              model={settings.data?.default_model ?? ""}
              onChange={(p, m) => save.mutate([p, m])}
            />
          </div>
        </div>
        <div className="flex min-w-0 flex-col gap-1.5">
          <span className="text-[13.5px] font-semibold text-fg">Chat IA (orquestrador)</span>
          <span className="leading-relaxed text-mute">
            Conversa com você, avalia ideias virais recentes e opera o Hub (cria moldes, playlists, manda produzir, agenda). Cada conversa escolhe o próprio modelo no topo do Chat.
          </span>
          <label className="mt-1 flex items-start gap-2 text-[12px] text-fg/90">
            <input
              type="checkbox"
              className="mt-0.5 shrink-0"
              checked={settings.data?.chat_auto_approve ?? true}
              onChange={(e) => toggleAutoApprove.mutate(e.target.checked)}
            />
            <span>
              Auto-aprovar ferramentas no Chat (modo headless)
              <span className="block text-[11px] text-mute">
                Evita que o Antigravity/Claude cancele a resposta ao usar servidores MCP ou ferramentas sem prompt interativo.
              </span>
            </span>
          </label>
        </div>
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
      <SectionHeading className="mb-2.5">Chaves (guardadas criptografadas no Windows)</SectionHeading>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          save.mutate();
        }}
        className="grid grid-cols-1 gap-3 rounded-lg border border-line bg-panel p-4 sm:grid-cols-2"
      >
        <label className="flex flex-col gap-1.5 text-[12px] text-mute sm:col-span-2">
          Google OAuth Client ID
          <input className={input} value={clientId} onChange={(e) => setClientId(e.target.value)} placeholder="xxxx.apps.googleusercontent.com" />
        </label>
        <label className="flex flex-col gap-1.5 text-[12px] text-mute">
          <span>Google Client Secret {s?.has_google_client_secret && <Saved />}</span>
          <input
            className={input}
            type="password"
            value={secret}
            onChange={(e) => setSecret(e.target.value)}
            placeholder={s?.has_google_client_secret ? "•••••• (deixe vazio para manter)" : "GOCSPX-…"}
          />
        </label>
        <label className="flex flex-col gap-1.5 text-[12px] text-mute">
          <span>Pixabay API key (grátis, opcional) {s?.has_pixabay_key && <Saved />}</span>
          <input
            className={input}
            type="password"
            value={pixabay}
            onChange={(e) => setPixabay(e.target.value)}
            placeholder={s?.has_pixabay_key ? "•••••• (deixe vazio para manter)" : "Sem chave: usa Wikimedia Commons"}
          />
        </label>
        <div className="flex flex-wrap items-center justify-between gap-2 sm:col-span-2">
          <button type="button" onClick={() => openUrl("https://pixabay.com/api/docs/")} className="flex items-center gap-1 text-left text-[12px] text-mute hover:text-fg">
            Pegar chave do Pixabay (crie conta, a chave aparece na página) <ExternalLink size={11} className="shrink-0" />
          </button>
          <Button variant="primary" busy={save.isPending}>
            Salvar chaves
          </Button>
        </div>
        {save.error && <p className="text-[12px] text-danger sm:col-span-2">{String(save.error)}</p>}
      </form>
    </section>
  );
}

const Saved = () => <span className="ml-1 text-success">salvo</span>;

function GoogleGuide() {
  const steps = [
    ["Crie um projeto", "console.cloud.google.com → Novo projeto (ex.: Dark Hub)."],
    ["Ative as APIs", "APIs e serviços → Biblioteca: YouTube Data API v3 e YouTube Analytics API."],
    [
      "Tela de consentimento",
      "Público externo. Adicione seu e-mail como usuário de teste e depois clique em Publicar app (status Em produção), senão o login expira a cada 7 dias.",
    ],
    ["Credenciais", "Criar credenciais → ID do cliente OAuth → tipo App para computador. Copie o Client ID e o Client Secret para cima."],
    [
      "Uploads públicos",
      "Projetos novos só sobem vídeos privados até passar na auditoria da API do YouTube (formulário gratuito). Até lá, publique pelo Studio mudando para público, ou agende e libere depois da aprovação.",
    ],
  ];
  return (
    <section className="mb-8">
      <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2">
        <SectionHeading>Conectar o YouTube: configuração única (10 min)</SectionHeading>
        <button onClick={() => openUrl("https://console.cloud.google.com/apis/credentials")} className="flex items-center gap-1 text-[12px] text-mute hover:text-fg">
          Abrir Google Cloud <ExternalLink size={11} />
        </button>
      </div>
      <ol className="divide-y divide-line rounded-lg border border-line bg-panel">
        {steps.map(([t, d], i) => (
          <li key={t} className="flex gap-3 px-4 py-3">
            <span className="grid size-5 shrink-0 place-items-center rounded-full bg-raised font-mono text-[11px] text-mute">{i + 1}</span>
            <div className="min-w-0 text-[13px]">
              <div className="font-medium text-fg">{t}</div>
              <div className="leading-relaxed text-mute select-text">{d}</div>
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
      <SectionHeading className="mb-2.5">{title}</SectionHeading>
      <div className="divide-y divide-line overflow-hidden rounded-lg border border-line bg-panel">
        {loading && <div className="px-4 py-3 text-[13px] text-mute">Verificando…</div>}
        {tools?.map((t) => (
          <Row key={t.id} t={t} />
        ))}
      </div>
    </section>
  );
}

function Row({ t }: { t: ToolStatus }) {
  const installed = t.path !== null;
  const ready = installed && t.logged_in !== false;
  const hint = !installed ? t.install_hint : t.logged_in === false ? t.login_hint : null;

  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-2 px-4 py-3 sm:flex-nowrap">
      <span className={`grid size-5 shrink-0 place-items-center rounded-full ${ready ? "bg-success/15 text-success" : "bg-danger/15 text-danger"}`}>
        {ready ? <Check size={12} strokeWidth={3} /> : <X size={12} strokeWidth={3} />}
      </span>
      <div className="min-w-0 flex-1">
        <div className="text-[13px] font-medium text-fg">{t.label}</div>
        <div className="truncate font-mono text-[11px] text-mute" title={t.path ?? undefined}>
          {installed ? t.version ?? t.path : "não encontrado"}
        </div>
      </div>
      {installed && t.logged_in !== null && (
        <span className={`shrink-0 font-mono text-[11.5px] ${t.logged_in ? "text-success" : "text-danger"}`}>
          {t.logged_in ? "logado" : "sem login"}
        </span>
      )}
      {hint && (
        <button
          onClick={() => navigator.clipboard.writeText(hint)}
          title="Copiar"
          className="flex max-w-full items-center gap-1.5 truncate rounded bg-raised px-2 py-1 font-mono text-[11px] text-mute hover:text-fg sm:max-w-sm"
        >
          <Copy size={11} className="shrink-0" /> <span className="truncate">{hint}</span>
        </button>
      )}
    </div>
  );
}
