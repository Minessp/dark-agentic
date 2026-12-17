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
  render_encoder: "auto" | "gpu" | "cpu";
  gpu_encoder: string | null;
  connector_tts: string;
  connector_tts_voice: string;
  connector_video: string;
  connector_video_model: string;
  connector_llm: string;
  connector_llm_model: string;
  has_google_client_secret: boolean;
  has_pexels_key: boolean;
  has_pixabay_key: boolean;
};

type ConnectorStatus = {
  id: string;
  area: "tts" | "video" | "llm";
  name: string;
  badge: string;
  description: string;
  requires_key: boolean;
  has_key: boolean;
  default_model: string;
  docs_url: string;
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
      <RenderGpuSection />
      <ConnectorsSection />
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

const GPU_LABELS: Record<string, string> = {
  h264_nvenc: "NVIDIA NVENC",
  h264_qsv: "Intel Quick Sync (QSV)",
  h264_amf: "AMD AMF",
};

function RenderGpuSection() {
  const qc = useQueryClient();
  const settings = useSettings();
  const mode = settings.data?.render_encoder ?? "auto";
  const gpu = settings.data?.gpu_encoder ?? null;

  const save = useMutation({
    mutationFn: (value: "auto" | "gpu" | "cpu") => invoke("save_setting", { key: "render_encoder", value }),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["settings"] }),
  });

  const options: { id: "auto" | "gpu" | "cpu"; label: string; desc: string }[] = [
    { id: "auto", label: "Automático (GPU → CPU)", desc: "Usa GPU quando disponível; cai para CPU (libx264) se falhar." },
    { id: "gpu", label: "Priorizar GPU", desc: "Força encoder de hardware com fallback automático para CPU em erro." },
    { id: "cpu", label: "Apenas CPU (libx264)", desc: "Mais lento, máxima compatibilidade e compressão previsível." },
  ];

  return (
    <section className="mb-8">
      <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2">
        <SectionHeading>Renderização de Vídeo (GPU + Fallback CPU)</SectionHeading>
        <span className={`rounded-full border px-2.5 py-0.5 font-mono text-[11px] ${gpu ? "border-success/40 bg-success/10 text-success" : "border-line bg-raised text-mute"}`}>
          {gpu ? `GPU detectada: ${GPU_LABELS[gpu] ?? gpu}` : "Sem GPU compatível · CPU libx264"}
        </span>
      </div>
      <div className="grid grid-cols-1 gap-2.5 rounded-lg border border-line bg-panel p-4 sm:grid-cols-3">
        {options.map((opt) => {
          const active = mode === opt.id;
          return (
            <button
              key={opt.id}
              type="button"
              onClick={() => save.mutate(opt.id)}
              className={`flex flex-col gap-1 rounded-md border p-3 text-left transition ${
                active ? "border-ember bg-ember/10" : "border-line bg-raised/40 hover:border-fg/30"
              }`}
            >
              <div className="flex items-center justify-between gap-2">
                <span className="text-[12.5px] font-semibold text-fg">{opt.label}</span>
                {active && <Check size={13} className="text-ember" />}
              </div>
              <span className="text-[11.5px] leading-relaxed text-mute">{opt.desc}</span>
            </button>
          );
        })}
      </div>
    </section>
  );
}

const CONNECTOR_SECRET_KEYS: Record<string, string> = {
  gemini_tts: "conn_google_ai_studio_key",
  elevenlabs: "conn_elevenlabs_key",
  openai_tts: "conn_openai_tts_key",
  fish_audio: "conn_fish_audio_key",
  cartesia: "conn_cartesia_key",
  playht: "conn_playht_key",
  higgsfield: "conn_higgsfield_key",
  google_veo: "conn_google_ai_studio_key",
  kling: "conn_kling_key",
  runway: "conn_runway_key",
  luma: "conn_luma_key",
  openrouter: "conn_openrouter_key",
  groq: "conn_groq_key",
  google_ai_studio: "conn_google_ai_studio_key",
  cerebras: "conn_cerebras_key",
  mistral: "conn_mistral_key",
};

function ConnectorsSection() {
  const qc = useQueryClient();
  const settings = useSettings();
  const connectors = useQuery({
    queryKey: ["connectors"],
    queryFn: () => invoke<ConnectorStatus[]>("list_connectors"),
  });
  const [area, setArea] = useState<"llm" | "tts" | "video">("llm");
  const [keyDrafts, setKeyDrafts] = useState<Record<string, string>>({});
  const [modelDraft, setModelDraft] = useState("");
  const [testResults, setTestResults] = useState<Record<string, { ok: boolean; msg: string }>>({});

  const testConn = useMutation({
    mutationFn: async (id: string) => {
      const msg = await invoke<string>("test_connector", { connectorId: id });
      return { id, msg };
    },
    onSuccess: ({ id, msg }) => {
      setTestResults((r) => ({ ...r, [id]: { ok: true, msg } }));
      if (id === activeId) qc.invalidateQueries({ queryKey: ["connector_models", activeId] });
    },
    onError: (err, id) => {
      setTestResults((r) => ({ ...r, [id]: { ok: false, msg: String(err) } }));
    },
  });

  const s = settings.data;
  const activeId =
    area === "llm" ? (s?.connector_llm ?? "cli") : area === "tts" ? (s?.connector_tts ?? "edge") : (s?.connector_video ?? "stock");
  const activeModel =
    area === "llm"
      ? (s?.connector_llm_model ?? "")
      : area === "tts"
        ? (s?.connector_tts_voice ?? "")
        : (s?.connector_video_model ?? "");

  useEffect(() => setModelDraft(activeModel), [area, activeModel]);

  const selectConnector = useMutation({
    mutationFn: async (id: string) => {
      const settingKey = area === "llm" ? "connector_llm" : area === "tts" ? "connector_tts" : "connector_video";
      await invoke("save_setting", { key: settingKey, value: id });
    },
    onSuccess: () => qc.invalidateQueries({ queryKey: ["settings"] }),
  });

  const saveModel = useMutation({
    mutationFn: async () => {
      const settingKey = area === "llm" ? "connector_llm_model" : area === "tts" ? "connector_tts_voice" : "connector_video_model";
      await invoke("save_setting", { key: settingKey, value: modelDraft });
    },
    onSuccess: () => qc.invalidateQueries({ queryKey: ["settings"] }),
  });

  const saveKey = useMutation({
    mutationFn: async ({ id, val }: { id: string; val: string }) => {
      const secretKey = CONNECTOR_SECRET_KEYS[id];
      if (!secretKey) return;
      await invoke("save_setting", { key: secretKey, value: val });
    },
    onSuccess: (_, vars) => {
      setKeyDrafts((d) => ({ ...d, [vars.id]: "" }));
      qc.invalidateQueries({ queryKey: ["connectors"] });
    },
  });

  const items = (connectors.data ?? []).filter((c) => c.area === area);
  const selectedDef = items.find((c) => c.id === activeId);

  const remoteModels = useQuery({
    queryKey: ["connector_models", activeId, selectedDef?.has_key],
    queryFn: () => invoke<string[]>("list_connector_models", { connectorId: activeId }),
    enabled: Boolean(selectedDef?.requires_key && selectedDef?.has_key),
    staleTime: 5 * 60 * 1000,
  });

  const tabs: { id: "llm" | "tts" | "video"; label: string }[] = [
    { id: "llm", label: "Roteiro / Router Free" },
    { id: "tts", label: "Voz / Narração (TTS)" },
    { id: "video", label: "Vídeo / Visuais" },
  ];

  return (
    <section className="mb-8">
      <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2">
        <SectionHeading>Conectores externos (Produção, Voz e Vídeo)</SectionHeading>
        <div className="flex rounded-md border border-line bg-panel p-0.5 text-[12px]">
          {tabs.map((t) => (
            <button
              key={t.id}
              type="button"
              onClick={() => setArea(t.id)}
              className={`rounded px-2.5 py-1 transition ${area === t.id ? "bg-raised font-medium text-fg" : "text-mute hover:text-fg"}`}
            >
              {t.label}
            </button>
          ))}
        </div>
      </div>

      <div className="rounded-lg border border-line bg-panel p-4">
        <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2 lg:grid-cols-3">
          {items.map((c) => {
            const active = activeId === c.id;
            const draft = keyDrafts[c.id] ?? "";
            return (
              <div
                key={c.id}
                className={`flex flex-col justify-between gap-2.5 rounded-md border p-3 transition ${
                  active ? "border-ember bg-ember/10" : "border-line bg-raised/35"
                }`}
              >
                <div>
                  <div className="flex items-start justify-between gap-2">
                    <button
                      type="button"
                      onClick={() => selectConnector.mutate(c.id)}
                      className="text-left text-[13px] font-semibold text-fg hover:text-ember"
                    >
                      {c.name}
                    </button>
                    <span className="shrink-0 rounded bg-raised px-1.5 py-0.5 font-mono text-[10px] text-mute">{c.badge}</span>
                  </div>
                  <p className="mt-1 text-[11.5px] leading-relaxed text-mute">{c.description}</p>
                </div>

                <div className="flex flex-col gap-1.5">
                  {c.requires_key && (
                    <div className="flex flex-col gap-1">
                      <div className="flex items-center gap-1.5">
                        <input
                          type="password"
                          className={`${input} h-7 flex-1 text-[11.5px]`}
                          placeholder={c.has_key ? "Chave salva (digite para trocar)" : "Cole a API key"}
                          value={draft}
                          onChange={(e) => setKeyDrafts((d) => ({ ...d, [c.id]: e.target.value }))}
                        />
                        <Button
                          type="button"
                          disabled={!draft.trim()}
                          busy={saveKey.isPending}
                          onClick={() => saveKey.mutate({ id: c.id, val: draft })}
                        >
                          Salvar
                        </Button>
                        <Button
                          type="button"
                          disabled={!c.has_key}
                          busy={testConn.isPending && testConn.variables === c.id}
                          onClick={() => testConn.mutate(c.id)}
                        >
                          Testar
                        </Button>
                      </div>
                      {testResults[c.id] && (
                        <span className={`truncate text-[11px] ${testResults[c.id].ok ? "text-success" : "text-danger"}`}>
                          {testResults[c.id].msg}
                        </span>
                      )}
                    </div>
                  )}
                  <div className="flex items-center justify-between gap-2 pt-0.5">
                    <button
                      type="button"
                      onClick={() => selectConnector.mutate(c.id)}
                      className={`inline-flex items-center gap-1 text-[11.5px] font-medium ${
                        active ? "text-ember" : "text-mute hover:text-fg"
                      }`}
                    >
                      {active ? (
                        <>
                          <Check size={12} /> Ativo na produção
                        </>
                      ) : (
                        "Usar na produção"
                      )}
                    </button>
                    {c.docs_url && (
                      <button
                        type="button"
                        onClick={() => openUrl(c.docs_url)}
                        className="inline-flex items-center gap-1 text-[11px] text-mute hover:text-fg"
                      >
                        API <ExternalLink size={10} />
                      </button>
                    )}
                  </div>
                </div>
              </div>
            );
          })}
        </div>

        {selectedDef && selectedDef.requires_key && (
          <div className="mt-3 flex flex-col gap-2 border-t border-line pt-3">
            <div className="flex flex-wrap items-end gap-2">
              <label className="flex min-w-0 flex-1 flex-col gap-1 text-[11.5px] text-mute">
                <span>
                  {area === "tts" ? "Modelo / Voice ID" : "Modelo"} ({selectedDef.name})
                </span>
                <input
                  list={`models-${activeId}`}
                  className={`${input} font-mono text-[12px]`}
                  placeholder={
                    remoteModels.data?.length
                      ? `Escolha um dos ${remoteModels.data.length} modelos da API ou digite…`
                      : "Digite o ID do modelo desejado ou clique em Buscar da API"
                  }
                  value={modelDraft}
                  onChange={(e) => setModelDraft(e.target.value)}
                />
                <datalist id={`models-${activeId}`}>
                  {(remoteModels.data ?? []).map((m) => (
                    <option key={m} value={m} />
                  ))}
                </datalist>
              </label>
              <Button
                type="button"
                disabled={!selectedDef.has_key}
                busy={remoteModels.isFetching}
                onClick={() => remoteModels.refetch()}
              >
                <RefreshCw size={12} /> Buscar da API
              </Button>
              <Button type="button" variant="primary" onClick={() => saveModel.mutate()} busy={saveModel.isPending}>
                Aplicar
              </Button>
            </div>
            {remoteModels.data && remoteModels.data.length > 0 && (
              <div className="flex items-center gap-2">
                <select
                  className={`${input} h-7 flex-1 font-mono text-[11.5px]`}
                  value={remoteModels.data.includes(modelDraft) ? modelDraft : ""}
                  onChange={(e) => {
                    if (e.target.value) setModelDraft(e.target.value);
                  }}
                >
                  <option value="">Selecionar modelo retornado ao vivo pela API ({remoteModels.data.length})…</option>
                  {remoteModels.data.map((m) => (
                    <option key={m} value={m}>
                      {m}
                    </option>
                  ))}
                </select>
              </div>
            )}
            {remoteModels.isError && (
              <span className="text-[11px] text-danger">Não foi possível listar modelos: {String(remoteModels.error)}</span>
            )}
          </div>
        )}
      </div>
    </section>
  );
}
