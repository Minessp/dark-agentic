import { invoke } from "@tauri-apps/api/core";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Check, Copy, ExternalLink, Eye, EyeOff, FolderOpen, Plus, Trash2 } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { Button, type Channel, Empty, ErrorNote, fileUrl, fmt, input, listChannels } from "../ui";

export default function Canais() {
  const qc = useQueryClient();
  const channels = useQuery({ queryKey: ["channels"], queryFn: listChannels });
  const [sel, setSel] = useState<number | null>(null);
  const create = useMutation({
    mutationFn: () => invoke<number>("create_channel", { name: "Novo canal", handle: null }),
    onSuccess: (id) => { setSel(id); qc.invalidateQueries({ queryKey: ["channels"] }); },
  });
  const current = channels.data?.find((c) => c.id === sel) ?? channels.data?.[0];

  return (
    <div className="flex h-full">
      <aside className="flex w-64 shrink-0 flex-col border-r border-line">
        <div className="flex items-center justify-between px-4 pt-5 pb-3">
          <h1 className="text-[15px] font-semibold tracking-tight">Canais</h1>
          <Button variant="primary" className="px-2 py-1 text-[12px]" onClick={() => create.mutate()} busy={create.isPending}>
            <Plus size={13} strokeWidth={2.5} /> Canal
          </Button>
        </div>
        <div className="flex-1 space-y-0.5 overflow-y-auto px-2 pb-3">
          {channels.data?.map((c) => (
            <button key={c.id} onClick={() => setSel(c.id)} className={`flex w-full items-center gap-2.5 rounded-md px-2 py-2 text-left ${current?.id === c.id ? "bg-raised" : "hover:bg-raised/50"}`}>
              {c.avatar ? <img src={fileUrl(c.avatar, c.id)} className="size-8 rounded-full" alt="" /> : <div className="size-8 rounded-full bg-raised" />}
              <div className="min-w-0 flex-1">
                <div className="truncate text-[13px]">{c.name}</div>
                <div className={`text-[11px] ${c.connected ? "text-emerald-400" : "text-mute"}`}>
                  {c.connected ? `conectado${c.subscribers != null ? ` · ${fmt(c.subscribers)} inscritos` : ""}` : "não conectado"}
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
  const [niche, setNiche] = useState("");
  const [lang, setLang] = useState(ch.identity.language ?? "pt-BR");
  const [stamp, setStamp] = useState(Date.now());

  const identity = useMutation({ mutationFn: () => invoke("generate_identity", { channelId: ch.id, niche, language: lang }), onSuccess: refresh });
  const kit = useMutation({ mutationFn: () => invoke("generate_kit", { channelId: ch.id }), onSuccess: () => { setStamp(Date.now()); refresh(); } });
  const connect = useMutation({ mutationFn: () => invoke("connect_channel", { channelId: ch.id }), onSuccess: refresh });
  const branding = useMutation({ mutationFn: () => invoke("apply_branding", { channelId: ch.id }) });
  const del = useMutation({ mutationFn: () => invoke("delete_channel", { id: ch.id }), onSuccess: () => { refresh(); onDeleted(); } });
  const id = ch.identity;

  return (
    <div className="mx-auto max-w-3xl px-8 py-7">
      <div className="mb-6 flex items-center gap-3">
        <h2 className="flex-1 truncate text-xl font-semibold tracking-tight">{ch.name}</h2>
        {ch.youtube_channel_id && (
          <Button variant="ghost" onClick={() => openUrl(`https://studio.youtube.com/channel/${ch.youtube_channel_id}`)}>
            YouTube Studio <ExternalLink size={12} />
          </Button>
        )}
        <Button variant="ghost" aria-label="Excluir canal" onClick={() => confirm(`Excluir "${ch.name}" do Hub? Tokens e cofre deste canal serão apagados (o canal no YouTube continua).`) && del.mutate()}>
          <Trash2 size={15} />
        </Button>
      </div>

      <Step n={1} title="Identidade" done={!!id.description}>
        <div className="flex gap-2">
          <input className={input} value={niche} onChange={(e) => setNiche(e.target.value)} placeholder="Nicho (ex.: mistérios históricos, finanças para jovens)" />
          <input className={`${input} w-28`} value={lang} onChange={(e) => setLang(e.target.value)} placeholder="pt-BR" />
          <Button variant="primary" onClick={() => identity.mutate()} busy={identity.isPending} disabled={!niche.trim()} className="shrink-0">
            {id.description ? "Gerar de novo" : "Gerar com IA"}
          </Button>
        </div>
        <ErrorNote error={identity.error} />
        {id.description && (
          <div className="grid gap-2 text-[13px]">
            <Field label="Nome" value={id.name ?? ch.name} />
            <Field label="@handle" value={id.handle ?? ""} />
            <Field label="Tagline" value={id.tagline ?? ""} />
            <Field label="Descrição" value={id.description} long />
            <Field label="Palavras-chave" value={(id.keywords ?? []).join(", ")} />
          </div>
        )}
      </Step>

      <Step n={2} title="Banner e avatar" done={!!ch.banner}>
        <Button onClick={() => kit.mutate()} busy={kit.isPending} disabled={!id.description}>
          {ch.banner ? "Gerar de novo" : "Gerar kit visual"}
        </Button>
        <ErrorNote error={kit.error} />
        {ch.banner && (
          <div className="flex items-start gap-4">
            <img src={fileUrl(ch.banner, stamp)} className="min-w-0 flex-1 rounded-md border border-line" alt="Banner" />
            {ch.avatar && <img src={fileUrl(ch.avatar, stamp)} className="size-24 rounded-full border border-line" alt="Avatar" />}
          </div>
        )}
      </Step>

      <Step n={3} title="Criar o canal no YouTube" done={!!ch.youtube_channel_id}>
        <p className="text-[13px] leading-relaxed text-mute">
          Uma conta Google pode ter até 100 canais (contas de marca). Abra a página, clique em <b className="text-white">Criar um canal</b>, cole o nome e confirme.
          Para um canal numa conta Google separada, crie a conta e guarde os dados no cofre abaixo.
        </p>
        <div className="flex gap-2">
          <Button onClick={() => openUrl("https://www.youtube.com/channel_switcher")}>Abrir YouTube <ExternalLink size={12} /></Button>
          <CopyBtn text={id.name ?? ch.name} label="Copiar nome" />
          {id.handle && <CopyBtn text={id.handle} label="Copiar handle" />}
        </div>
      </Step>

      <Step n={4} title="Conectar ao Hub" done={ch.connected}>
        <p className="text-[13px] text-mute">Abre o login do Google. Escolha o canal criado na lista de contas (inclusive contas de marca).</p>
        <Button variant="primary" onClick={() => connect.mutate()} busy={connect.isPending}>
          {ch.connected ? "Reconectar" : "Conectar canal"}
        </Button>
        {connect.isPending && <p className="text-[12px] text-mute">Termine o login no navegador…</p>}
        <ErrorNote error={connect.error} />
      </Step>

      <Step n={5} title="Aplicar branding" done={branding.isSuccess}>
        <p className="text-[13px] text-mute">Envia banner, descrição, palavras-chave, país e idioma. A API do YouTube não aceita foto de perfil: envie o avatar pelo Studio.</p>
        <div className="flex flex-wrap gap-2">
          <Button variant="primary" onClick={() => branding.mutate()} busy={branding.isPending} disabled={!ch.connected || !ch.banner}>
            Aplicar no YouTube
          </Button>
          {ch.avatar && <Button onClick={() => revealItemInDir(ch.avatar!)}><FolderOpen size={13} /> Arquivo do avatar</Button>}
          {ch.youtube_channel_id && (
            <Button onClick={() => openUrl(`https://studio.youtube.com/channel/${ch.youtube_channel_id}/editing/images`)}>
              Enviar avatar no Studio <ExternalLink size={12} />
            </Button>
          )}
        </div>
        {branding.isSuccess && <p className="text-[12px] text-emerald-400">Branding aplicado.</p>}
        <ErrorNote error={branding.error} />
      </Step>

      <Step n={6} title="Cofre de credenciais" done={false}>
        <Vault channelId={ch.id} />
      </Step>
    </div>
  );
}

function Step({ n, title, done, children }: { n: number; title: string; done: boolean; children: ReactNode }) {
  return (
    <section className="relative mb-3 rounded-lg border border-line bg-panel p-4">
      <div className="mb-3 flex items-center gap-2.5">
        <span className={`grid size-5 place-items-center rounded-full text-[11px] font-medium ${done ? "bg-emerald-500/15 text-emerald-400" : "bg-raised text-mute"}`}>
          {done ? <Check size={12} strokeWidth={3} /> : n}
        </span>
        <h3 className="text-[14px] font-medium">{title}</h3>
      </div>
      <div className="flex flex-col gap-3 pl-7">{children}</div>
    </section>
  );
}

function Field({ label, value, long }: { label: string; value: string; long?: boolean }) {
  return (
    <div className="group flex gap-3">
      <span className="w-28 shrink-0 text-mute">{label}</span>
      <span className={`flex-1 select-text ${long ? "whitespace-pre-wrap" : "truncate"}`}>{value}</span>
      <button onClick={() => navigator.clipboard.writeText(value)} className="opacity-0 group-hover:opacity-100 text-mute hover:text-white" aria-label={`Copiar ${label}`}>
        <Copy size={13} />
      </button>
    </div>
  );
}

function CopyBtn({ text, label }: { text: string; label: string }) {
  const [ok, setOk] = useState(false);
  return (
    <Button variant="ghost" onClick={() => { navigator.clipboard.writeText(text); setOk(true); setTimeout(() => setOk(false), 1200); }}>
      {ok ? <Check size={13} /> : <Copy size={13} />} {label}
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
  const data = useQuery({ queryKey: ["vault", channelId], queryFn: async () => JSON.parse(await invoke<string>("get_vault", { channelId })) as Record<string, string> });
  const [v, setV] = useState<Record<string, string>>({});
  const [show, setShow] = useState(false);
  useEffect(() => setV(data.data ?? {}), [data.data]);
  const save = useMutation({ mutationFn: () => invoke("save_vault", { channelId, data: JSON.stringify(v) }) });
  const all = VAULT_FIELDS.filter(([k]) => v[k]).map(([k, l]) => `${l}: ${v[k]}`).join("\n");

  return (
    <>
      <p className="text-[13px] text-mute">Criptografado com a sua conta do Windows (DPAPI). Só este usuário do Windows consegue ler.</p>
      <div className="grid grid-cols-2 gap-2">
        {VAULT_FIELDS.map(([k, label, secret]) => (
          <label key={k} className={`flex flex-col gap-1 text-[12px] text-mute ${k === "codes" || k === "notes" ? "col-span-2" : ""}`}>
            {label}
            {k === "codes" || k === "notes" ? (
              <textarea rows={2} className={`${input} resize-y font-mono ${secret && !show ? "[-webkit-text-security:disc]" : ""}`} value={v[k] ?? ""} onChange={(e) => setV({ ...v, [k]: e.target.value })} />
            ) : (
              <input className={input} type={secret && !show ? "password" : "text"} value={v[k] ?? ""} onChange={(e) => setV({ ...v, [k]: e.target.value })} />
            )}
          </label>
        ))}
      </div>
      <div className="flex gap-2">
        <Button variant="primary" onClick={() => save.mutate()} busy={save.isPending}>{save.isSuccess ? "Salvo" : "Salvar no cofre"}</Button>
        <Button variant="ghost" onClick={() => setShow(!show)}>{show ? <EyeOff size={13} /> : <Eye size={13} />} {show ? "Ocultar" : "Mostrar"}</Button>
        <CopyBtn text={all} label="Copiar tudo" />
      </div>
      <ErrorNote error={save.error} />
    </>
  );
}
