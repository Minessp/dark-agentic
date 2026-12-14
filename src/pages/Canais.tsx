import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Check, Copy, ExternalLink, Eye, EyeOff, FolderOpen, Pencil, Plus, Trash2, Undo2 } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { Button, type Channel, Empty, ErrorNote, fileUrl, fmt, input, listChannels } from "../ui";

export default function Canais() {
  const qc = useQueryClient();
  const channels = useQuery({ queryKey: ["channels"], queryFn: listChannels });
  const [sel, setSel] = useState<number | null>(null);
  const create = useMutation({
    mutationFn: () => invoke<number>("create_channel", { name: "Novo canal", handle: null }),
    onSuccess: (id) => {
      setSel(id);
      qc.invalidateQueries({ queryKey: ["channels"] });
    },
  });
  const list = channels.data ?? [];
  const current = list.find((c) => c.id === sel) ?? list[0];

  return (
    <div className="flex h-full flex-col md:flex-row">
      {/* Compact channel switcher on narrow viewports */}
      <div className="flex items-center gap-2 border-b border-line bg-panel px-4 py-3 md:hidden">
        <select
          aria-label="Selecionar canal"
          className={`${input} flex-1`}
          value={current?.id ?? ""}
          onChange={(e) => setSel(e.target.value ? Number(e.target.value) : null)}
        >
          {list.length === 0 && <option value="">Nenhum canal ainda</option>}
          {list.map((c) => (
            <option key={c.id} value={c.id}>
              {c.name} {c.connected ? "• conectado" : "• não conectado"}
            </option>
          ))}
        </select>
        <Button variant="primary" className="px-2.5 py-1.5 text-[12px]" onClick={() => create.mutate()} busy={create.isPending}>
          <Plus size={13} strokeWidth={2.5} /> Canal
        </Button>
      </div>

      {/* Desktop channel sidebar */}
      <aside className="hidden w-56 shrink-0 flex-col border-r border-line bg-panel/40 md:flex lg:w-64">
        <div className="flex items-center justify-between px-4 pt-5 pb-3">
          <h1 className="font-display text-[16px] font-semibold tracking-[-0.02em] text-fg">Canais</h1>
          <Button variant="primary" className="px-2 py-1 text-[12px]" onClick={() => create.mutate()} busy={create.isPending}>
            <Plus size={13} strokeWidth={2.5} /> Canal
          </Button>
        </div>
        <div className="flex-1 space-y-0.5 overflow-y-auto px-2 pb-3">
          {list.map((c) => (
            <button
              key={c.id}
              onClick={() => setSel(c.id)}
              className={`flex w-full items-center gap-2.5 rounded-md px-2 py-2 text-left transition-colors ${
                current?.id === c.id ? "bg-raised text-fg" : "text-fg/85 hover:bg-raised/50"
              }`}
            >
              {c.avatar ? (
                <img src={fileUrl(c.avatar, c.id)} className="size-8 shrink-0 rounded-full object-cover" alt="" />
              ) : (
                <div className="grid size-8 shrink-0 place-items-center rounded-full bg-raised text-[12px] font-semibold text-mute">
                  {c.name.slice(0, 1).toUpperCase()}
                </div>
              )}
              <div className="min-w-0 flex-1">
                <div className="truncate text-[13px] font-medium">{c.name}</div>
                <div className={`truncate font-mono text-[11px] tabular-nums ${c.connected ? "text-success" : "text-mute"}`}>
                  {c.connected ? `conectado${c.subscribers != null ? ` · ${fmt(c.subscribers)}` : ""}` : "não conectado"}
                </div>
              </div>
            </button>
          ))}
        </div>
      </aside>

      <section className="min-w-0 flex-1 overflow-y-auto">
        {current ? (
          <Studio key={current.id} ch={current} onDeleted={() => setSel(null)} />
        ) : (
          <Empty>Crie seu primeiro canal. O Hub gera identidade, banner e avatar, conecta ao YouTube e guarda as credenciais.</Empty>
        )}
      </section>
    </div>
  );
}

function Studio({ ch, onDeleted }: { ch: Channel; onDeleted: () => void }) {
  const qc = useQueryClient();
  const refresh = () => qc.invalidateQueries({ queryKey: ["channels"] });
  const id = ch.identity;

  const [niche, setNiche] = useState("");
  const [lang, setLang] = useState(id.language ?? "pt-BR");
  const [stamp, setStamp] = useState(Date.now());
  useEffect(() => {
    let dead = false;
    let unsub: (() => void) | undefined;
    void listen<number>("channels", ({ payload }) => {
      if (!dead && (payload === ch.id || payload === 0)) setStamp(Date.now());
    }).then((fn) => {
      if (dead) fn();
      else unsub = fn;
    });
    return () => {
      dead = true;
      unsub?.();
    };
  }, [ch.id]);
  const [editingId, setEditingId] = useState(false);
  const [draftName, setDraftName] = useState("");
  const [draftHandle, setDraftHandle] = useState("");
  const [draftTagline, setDraftTagline] = useState("");
  const [draftDesc, setDraftDesc] = useState("");
  const [draftKeywords, setDraftKeywords] = useState("");

  function startEditIdentity() {
    setDraftName(id.name ?? ch.name);
    setDraftHandle((id.handle ?? ch.handle ?? "").replace(/^@/, ""));
    setDraftTagline(id.tagline ?? "");
    setDraftDesc(id.description ?? "");
    setDraftKeywords((id.keywords ?? []).join(", "));
    setEditingId(true);
  }

  const identity = useMutation({
    mutationFn: () => invoke("generate_identity", { channelId: ch.id, niche, language: lang }),
    onSuccess: () => {
      setEditingId(false);
      void refresh();
    },
  });
  const undoId = useMutation({
    mutationFn: () => invoke("undo_identity", { channelId: ch.id }),
    onSuccess: () => {
      setEditingId(false);
      void refresh();
    },
  });
  const saveId = useMutation({
    mutationFn: () =>
      invoke("save_identity", {
        channelId: ch.id,
        identity: {
          ...id,
          name: draftName.trim() || ch.name,
          handle: draftHandle.trim().replace(/^@/, ""),
          tagline: draftTagline.trim(),
          description: draftDesc.trim(),
          keywords: draftKeywords
            .split(",")
            .map((k) => k.trim())
            .filter(Boolean),
          language: lang.trim() || id.language || "pt-BR",
        },
      }),
    onSuccess: () => {
      setEditingId(false);
      void refresh();
    },
  });

  const kit = useMutation({
    mutationFn: () => invoke("generate_kit", { channelId: ch.id }),
    onSuccess: () => {
      setStamp(Date.now());
      void refresh();
    },
  });
  const connect = useMutation({ mutationFn: () => invoke("connect_channel", { channelId: ch.id }), onSuccess: refresh });
  const branding = useMutation({ mutationFn: () => invoke("apply_branding", { channelId: ch.id }) });
  const del = useMutation({
    mutationFn: () => invoke("delete_channel", { id: ch.id }),
    onSuccess: () => {
      void refresh();
      onDeleted();
    },
  });

  const copyName = ch.connected ? ch.name : (id.name ?? ch.name);
  const copyHandle = (ch.connected && ch.handle ? ch.handle : id.handle) ?? "";

  function onGenerateClick() {
    if (id.description && !confirm("Substituir a identidade atual por uma nova geração da IA? Você poderá desfazer depois.")) {
      return;
    }
    identity.mutate();
  }

  return (
    <div className="mx-auto max-w-3xl px-4 py-5 sm:px-6 lg:px-8 lg:py-7">
      <div className="mb-6 flex flex-wrap items-center gap-2 sm:gap-3">
        <h2 className="min-w-0 flex-1 truncate text-[20px] font-semibold tracking-[-0.02em] text-fg">{ch.name}</h2>
        {ch.youtube_channel_id && (
          <Button variant="ghost" onClick={() => openUrl(`https://studio.youtube.com/channel/${ch.youtube_channel_id}`)}>
            YouTube Studio <ExternalLink size={12} />
          </Button>
        )}
        <Button
          variant="ghost"
          aria-label="Excluir canal"
          onClick={() => confirm(`Excluir "${ch.name}" do Hub? Tokens e cofre deste canal serão apagados (o canal no YouTube continua).`) && del.mutate()}
        >
          <Trash2 size={15} />
        </Button>
      </div>

      <Step
        n={1}
        title="Identidade"
        done={!!id.description}
        actions={
          <div className="flex items-center gap-1.5">
            {ch.has_previous_identity && (
              <Button variant="ghost" className="px-2 py-1 text-[12px]" onClick={() => undoId.mutate()} busy={undoId.isPending}>
                <Undo2 size={13} /> Desfazer
              </Button>
            )}
            {id.description && !editingId && (
              <Button variant="ghost" className="px-2 py-1 text-[12px]" onClick={startEditIdentity}>
                <Pencil size={12} /> Editar
              </Button>
            )}
          </div>
        }
      >
        <div className="flex flex-col gap-2 sm:flex-row">
          <input
            className={`${input} flex-1`}
            value={niche}
            onChange={(e) => setNiche(e.target.value)}
            placeholder="Nicho (ex.: mistérios históricos, finanças para jovens)"
          />
          <div className="flex gap-2">
            <input className={`${input} w-28 sm:w-24`} value={lang} onChange={(e) => setLang(e.target.value)} placeholder="pt-BR" />
            <Button variant="primary" onClick={onGenerateClick} busy={identity.isPending} disabled={!niche.trim()} className="flex-1 sm:flex-none">
              {id.description ? "Gerar de novo" : "Gerar com IA"}
            </Button>
          </div>
        </div>
        <ErrorNote error={identity.error ?? undoId.error ?? saveId.error} />

        {editingId ? (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              saveId.mutate();
            }}
            className="flex min-w-0 flex-col gap-2.5 rounded-md border border-line bg-ink/50 p-3"
          >
            <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
              <label className="flex flex-col gap-1 text-[12px] text-mute">
                Nome
                <input className={input} value={draftName} onChange={(e) => setDraftName(e.target.value)} />
              </label>
              <label className="flex flex-col gap-1 text-[12px] text-mute">
                @handle (sem @)
                <input className={input} value={draftHandle} onChange={(e) => setDraftHandle(e.target.value)} placeholder="alemdovisivel" />
              </label>
            </div>
            <label className="flex flex-col gap-1 text-[12px] text-mute">
              Tagline
              <input className={input} value={draftTagline} onChange={(e) => setDraftTagline(e.target.value)} />
            </label>
            <label className="flex flex-col gap-1 text-[12px] text-mute">
              Descrição
              <textarea rows={4} className={`${input} resize-y`} value={draftDesc} onChange={(e) => setDraftDesc(e.target.value)} />
            </label>
            <label className="flex flex-col gap-1 text-[12px] text-mute">
              Palavras-chave (separadas por vírgula)
              <textarea rows={2} className={`${input} resize-y`} value={draftKeywords} onChange={(e) => setDraftKeywords(e.target.value)} />
            </label>
            <div className="flex flex-wrap gap-2">
              <Button variant="primary" busy={saveId.isPending}>
                Salvar alterações
              </Button>
              <Button type="button" variant="ghost" onClick={() => setEditingId(false)}>
                Cancelar
              </Button>
            </div>
          </form>
        ) : (
          id.description && (
            <div className="flex min-w-0 flex-col gap-2.5 text-[13px]">
              <Field label="Nome" value={id.name ?? ch.name} />
              <Field label="@handle" value={id.handle ?? ""} />
              <Field label="Tagline" value={id.tagline ?? ""} />
              <Field label="Descrição" value={id.description} long />
              <Field label="Palavras-chave" value={(id.keywords ?? []).join(", ")} long />
            </div>
          )
        )}
      </Step>

      <Step n={2} title="Banner, avatar e marca d'água" done={!!ch.banner}>
        <div>
          <Button onClick={() => kit.mutate()} busy={kit.isPending} disabled={!id.description}>
            {ch.banner ? "Gerar de novo" : "Gerar kit visual"}
          </Button>
        </div>
        <ErrorNote error={kit.error} />
        {ch.banner && (
          <div className="flex flex-col items-start gap-4 sm:flex-row">
            <img src={fileUrl(ch.banner, stamp)} className="w-full min-w-0 flex-1 rounded-md border border-line" alt="Banner" />
            {ch.avatar && <img src={fileUrl(ch.avatar, stamp)} className="size-20 shrink-0 rounded-full border border-line sm:size-24" alt="Avatar" />}
            {ch.watermark && <img src={fileUrl(ch.watermark, stamp)} className="size-12 shrink-0 rounded-md border border-line bg-raised" alt="Marca d'água" title="Marca d'água (150x150)" />}
          </div>
        )}
      </Step>

      <Step n={3} title="Criar o canal no YouTube" done={!!ch.youtube_channel_id}>
        <p className="text-[13px] leading-relaxed text-mute">
          Uma conta Google pode ter até 100 canais (contas de marca). Abra a página, clique em <b className="text-fg">Criar um canal</b>, cole o nome e confirme.
          Para um canal numa conta Google separada, crie a conta e guarde os dados no cofre abaixo.
        </p>
        <div className="flex flex-wrap gap-2">
          <Button onClick={() => openUrl("https://www.youtube.com/channel_switcher")}>
            Abrir YouTube <ExternalLink size={12} />
          </Button>
          <CopyBtn text={copyName} label="Copiar nome" />
          {copyHandle && <CopyBtn text={copyHandle} label="Copiar handle" />}
        </div>
      </Step>

      <Step n={4} title="Conectar ao Hub" done={ch.connected}>
        <p className="text-[13px] text-mute">Abre o login do Google. Escolha o canal criado na lista de contas (inclusive contas de marca).</p>
        <div>
          <Button variant="primary" onClick={() => connect.mutate()} busy={connect.isPending}>
            {ch.connected ? "Reconectar" : "Conectar canal"}
          </Button>
        </div>
        {connect.isPending && <p className="text-[12px] text-mute">Termine o login no navegador…</p>}
        <ErrorNote error={connect.error} />
      </Step>

      <Step n={5} title="Aplicar branding" done={branding.isSuccess}>
        <p className="text-[13px] text-mute">Envia banner, descrição, palavras-chave, país e idioma. A API do YouTube não aceita foto de perfil: envie o avatar pelo Studio.</p>
        <div className="flex flex-wrap gap-2">
          <Button variant="primary" onClick={() => branding.mutate()} busy={branding.isPending} disabled={!ch.connected || !ch.banner}>
            Aplicar no YouTube
          </Button>
          {ch.avatar && (
            <Button onClick={() => revealItemInDir(ch.avatar!)}>
              <FolderOpen size={13} /> Arquivo do avatar
            </Button>
          )}
          {ch.watermark && (
            <Button onClick={() => revealItemInDir(ch.watermark!)}>
              <FolderOpen size={13} /> Marca d'água
            </Button>
          )}
          {ch.youtube_channel_id && (
            <Button onClick={() => openUrl(`https://studio.youtube.com/channel/${ch.youtube_channel_id}/editing/images`)}>
              Enviar avatar no Studio <ExternalLink size={12} />
            </Button>
          )}
        </div>
        {branding.isSuccess && <p className="text-[12px] text-success">Branding aplicado.</p>}
        <ErrorNote error={branding.error} />
      </Step>

      <Step n={6} title="Cofre de credenciais" done={false}>
        <Vault channelId={ch.id} />
      </Step>
    </div>
  );
}

function Step({ n, title, done, actions, children }: { n: number; title: string; done: boolean; actions?: ReactNode; children: ReactNode }) {
  return (
    <section className="relative mb-3 min-w-0 overflow-hidden rounded-lg border border-line bg-panel p-4">
      <div className="mb-3 flex flex-wrap items-center gap-2.5">
        <span
          className={`grid size-5 shrink-0 place-items-center rounded-full font-mono text-[11px] font-semibold ${
            done ? "bg-success/15 text-success" : "bg-raised text-mute"
          }`}
        >
          {done ? <Check size={12} strokeWidth={3} /> : n}
        </span>
        <h3 className="min-w-0 flex-1 text-[14.5px] font-semibold text-fg">{title}</h3>
        {actions}
      </div>
      <div className="flex min-w-0 flex-col gap-3 sm:pl-7">{children}</div>
    </section>
  );
}

function Field({ label, value, long }: { label: string; value: string; long?: boolean }) {
  return (
    <div className="group flex min-w-0 flex-col gap-0.5 sm:flex-row sm:items-baseline sm:gap-3">
      <span className="text-[12px] text-mute sm:w-28 sm:shrink-0 sm:text-[13px]">{label}</span>
      <div className="flex min-w-0 flex-1 items-start gap-2">
        <span className={`min-w-0 flex-1 break-words select-text text-fg/95 ${long ? "whitespace-pre-wrap leading-relaxed" : "truncate"}`}>
          {value}
        </span>
        <button
          onClick={() => navigator.clipboard.writeText(value)}
          className="shrink-0 text-mute opacity-70 transition-opacity hover:text-fg sm:opacity-0 sm:group-hover:opacity-100"
          aria-label={`Copiar ${label}`}
        >
          <Copy size={13} />
        </button>
      </div>
    </div>
  );
}

function CopyBtn({ text, label }: { text: string; label: string }) {
  const [ok, setOk] = useState(false);
  return (
    <Button
      variant="ghost"
      onClick={() => {
        navigator.clipboard.writeText(text);
        setOk(true);
        setTimeout(() => setOk(false), 1200);
      }}
    >
      {ok ? <Check size={13} className="text-success" /> : <Copy size={13} />} {label}
    </Button>
  );
}

const VAULT_FIELDS: [key: string, label: string, secret?: boolean][] = [
  ["email", "E-mail da conta"],
  ["password", "Senha", true],
  ["recovery", "E-mail de recuperação"],
  ["phone", "Telefone"],
  ["codes", "Códigos 2FA de backup", true],
  ["notes", "Notas"],
];

function Vault({ channelId }: { channelId: number }) {
  const data = useQuery({
    queryKey: ["vault", channelId],
    queryFn: async () => JSON.parse(await invoke<string>("get_vault", { channelId })) as Record<string, string>,
  });
  const [v, setV] = useState<Record<string, string>>({});
  const [show, setShow] = useState(false);
  useEffect(() => setV(data.data ?? {}), [data.data]);
  const save = useMutation({ mutationFn: () => invoke("save_vault", { channelId, data: JSON.stringify(v) }) });
  const all = VAULT_FIELDS.filter(([k]) => v[k])
    .map(([k, l]) => `${l}: ${v[k]}`)
    .join("\n");

  return (
    <>
      <p className="text-[13px] text-mute">Criptografado com a sua conta do Windows (DPAPI). Só este usuário do Windows consegue ler.</p>
      <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
        {VAULT_FIELDS.map(([k, label, secret]) => (
          <label key={k} className={`flex flex-col gap-1 text-[12px] text-mute ${k === "codes" || k === "notes" ? "sm:col-span-2" : ""}`}>
            {label}
            {k === "codes" || k === "notes" ? (
              <textarea
                rows={2}
                className={`${input} resize-y font-mono ${secret && !show ? "[-webkit-text-security:disc]" : ""}`}
                value={v[k] ?? ""}
                onChange={(e) => setV({ ...v, [k]: e.target.value })}
              />
            ) : (
              <input
                className={input}
                type={secret && !show ? "password" : "text"}
                value={v[k] ?? ""}
                onChange={(e) => setV({ ...v, [k]: e.target.value })}
              />
            )}
          </label>
        ))}
      </div>
      <div className="flex flex-wrap gap-2">
        <Button variant="primary" onClick={() => save.mutate()} busy={save.isPending}>
          {save.isSuccess ? "Salvo" : "Salvar no cofre"}
        </Button>
        <Button variant="ghost" onClick={() => setShow(!show)}>
          {show ? <EyeOff size={13} /> : <Eye size={13} />} {show ? "Ocultar" : "Mostrar"}
        </Button>
        <CopyBtn text={all} label="Copiar tudo" />
      </div>
      <ErrorNote error={save.error} />
    </>
  );
}
