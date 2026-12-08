import { invoke } from "@tauri-apps/api/core";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Plus, Trash2 } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";

type Channel = { id: number; name: string; handle: string | null };
export type Mold = {
  id: number;
  channel_id: number | null;
  name: string;
  niche: string;
  language: string;
  tone: string;
  voice: string;
  format: "long" | "short" | "both";
  style: string;
  base_prompt: string;
  title_rules: string;
  thumb_rules: string;
};

const EMPTY: Mold = {
  id: 0, channel_id: null, name: "", niche: "", language: "pt-BR", tone: "", voice: "pt-BR-AntonioNeural",
  format: "both", style: "dinamico", base_prompt: "", title_rules: "", thumb_rules: "",
};

const STYLES = [
  { id: "dinamico", label: "Dinâmico: cortes rápidos + zoom" },
  { id: "documental", label: "Documental: Ken Burns lento" },
  { id: "legendado", label: "Legendado: legenda grande, foco em Shorts" },
];
const FORMATS = [
  { id: "both", label: "Long + Short" },
  { id: "long", label: "Long 16:9" },
  { id: "short", label: "Short 9:16" },
];
// Edge TTS neural voices (free). Any valid name typed in works.
const VOICES = ["pt-BR-AntonioNeural", "pt-BR-FranciscaNeural", "pt-BR-ThalitaMultilingualNeural", "en-US-AndrewMultilingualNeural", "en-US-AvaMultilingualNeural", "es-ES-AlvaroNeural", "es-MX-DaliaNeural"];

export default function Moldes() {
  const qc = useQueryClient();
  const channels = useQuery({ queryKey: ["channels"], queryFn: () => invoke<Channel[]>("list_channels") });
  const molds = useQuery({ queryKey: ["molds"], queryFn: () => invoke<Mold[]>("list_molds") });
  const [edit, setEdit] = useState<Mold | null>(null);
  const [newChannel, setNewChannel] = useState("");

  const refresh = () => qc.invalidateQueries({ queryKey: ["channels"] }).then(() => qc.invalidateQueries({ queryKey: ["molds"] }));
  const addChannel = useMutation({
    mutationFn: (name: string) => invoke<number>("create_channel", { name, handle: null }),
    onSuccess: () => { setNewChannel(""); refresh(); },
  });
  const delChannel = useMutation({ mutationFn: (id: number) => invoke("delete_channel", { id }), onSuccess: refresh });

  const byChannel = (cid: number | null) => (molds.data ?? []).filter((m) => m.channel_id === cid);
  const loose = byChannel(null);

  return (
    <div className="flex h-full">
      <aside className="flex w-72 shrink-0 flex-col border-r border-line">
        <div className="flex items-center justify-between px-4 pt-5 pb-3">
          <h1 className="text-[15px] font-semibold tracking-tight">Moldes</h1>
          <button onClick={() => setEdit({ ...EMPTY })} className="flex items-center gap-1 rounded-md bg-chroma px-2 py-1 text-[12px] font-medium text-ink">
            <Plus size={13} strokeWidth={2.5} /> Molde
          </button>
        </div>
        <div className="flex-1 overflow-y-auto px-2 pb-3">
          {channels.data?.map((c) => (
            <Group key={c.id} title={c.name} onDelete={() => confirm(`Excluir o canal "${c.name}" e seus moldes?`) && delChannel.mutate(c.id)}>
              {byChannel(c.id).map((m) => <Item key={m.id} m={m} active={edit?.id === m.id} onClick={() => setEdit(m)} />)}
              <button onClick={() => setEdit({ ...EMPTY, channel_id: c.id })} className="w-full px-3 py-1 text-left text-[12px] text-mute/70 hover:text-white">
                + molde neste canal
              </button>
            </Group>
          ))}
          {loose.length > 0 && (
            <Group title="Sem canal">{loose.map((m) => <Item key={m.id} m={m} active={edit?.id === m.id} onClick={() => setEdit(m)} />)}</Group>
          )}
        </div>
        <form
          onSubmit={(e) => { e.preventDefault(); if (newChannel.trim()) addChannel.mutate(newChannel.trim()); }}
          className="flex gap-1.5 border-t border-line p-3"
        >
          <input value={newChannel} onChange={(e) => setNewChannel(e.target.value)} placeholder="Novo canal" className={`${input} flex-1`} />
          <button disabled={!newChannel.trim()} className="rounded-md border border-line px-2.5 text-[12px] text-mute hover:text-white disabled:opacity-40">
            Criar
          </button>
        </form>
      </aside>

      <section className="min-w-0 flex-1 overflow-y-auto">
        {edit ? (
          <Editor key={edit.id || "new"} mold={edit} channels={channels.data ?? []} onSaved={(m) => { setEdit(m); refresh(); }} onDeleted={() => { setEdit(null); refresh(); }} />
        ) : (
          <div className="grid h-full place-items-center px-8 text-center text-[13px] text-mute">
            Cada canal tem um ou mais moldes: nicho, tom, voz, formato e estilo.
            <br />
            Crie um canal na barra lateral e depois um molde.
          </div>
        )}
      </section>
    </div>
  );
}

const input = "rounded-md border border-line bg-ink px-2.5 py-1.5 text-[13px] outline-none placeholder:text-mute/50 focus:border-mute/60";

function Group({ title, children, onDelete }: { title: string; children: ReactNode; onDelete?: () => void }) {
  return (
    <div className="group/g mb-3">
      <div className="flex items-center px-3 py-1 text-[11px] font-medium text-mute">
        <span className="flex-1 truncate">{title}</span>
        {onDelete && (
          <button onClick={onDelete} aria-label={`Excluir ${title}`} className="opacity-0 group-hover/g:opacity-100 hover:text-danger">
            <Trash2 size={12} />
          </button>
        )}
      </div>
      {children}
    </div>
  );
}

function Item({ m, active, onClick }: { m: Mold; active: boolean; onClick: () => void }) {
  return (
    <button onClick={onClick} className={`flex w-full flex-col rounded-md px-3 py-1.5 text-left ${active ? "bg-raised" : "hover:bg-raised/50"}`}>
      <span className="truncate text-[13px]">{m.name}</span>
      <span className="truncate text-[11px] text-mute">{m.niche || "sem nicho"} · {FORMATS.find((f) => f.id === m.format)?.label}</span>
    </button>
  );
}

function Editor({ mold, channels, onSaved, onDeleted }: { mold: Mold; channels: Channel[]; onSaved: (m: Mold) => void; onDeleted: () => void }) {
  const [m, setM] = useState(mold);
  useEffect(() => setM(mold), [mold]);
  const set = <K extends keyof Mold>(k: K) => (v: Mold[K]) => setM((x) => ({ ...x, [k]: v }));

  const save = useMutation({ mutationFn: () => invoke<number>("save_mold", { mold: m }), onSuccess: (id) => onSaved({ ...m, id }) });
  const del = useMutation({ mutationFn: () => invoke("delete_mold", { id: m.id }), onSuccess: onDeleted });

  return (
    <form onSubmit={(e) => { e.preventDefault(); save.mutate(); }} className="mx-auto max-w-2xl px-8 py-7">
      <div className="mb-6 flex items-center gap-3">
        <input value={m.name} onChange={(e) => set("name")(e.target.value)} placeholder="Nome do molde" autoFocus={!m.id}
          className="min-w-0 flex-1 bg-transparent text-xl font-semibold tracking-tight outline-none placeholder:text-mute/40" />
        {m.id > 0 && (
          <button type="button" onClick={() => confirm("Excluir este molde?") && del.mutate()} className="rounded-md p-1.5 text-mute hover:text-danger" aria-label="Excluir molde">
            <Trash2 size={16} />
          </button>
        )}
        <button disabled={!m.name.trim() || save.isPending} className="rounded-md bg-chroma px-4 py-1.5 text-[13px] font-medium text-ink disabled:opacity-40">
          {save.isPending ? "Salvando…" : "Salvar"}
        </button>
      </div>
      {(save.error || del.error) && <p className="mb-4 text-[13px] text-danger">{String(save.error ?? del.error)}</p>}

      <div className="grid grid-cols-2 gap-4">
        <Field label="Canal">
          <select value={m.channel_id ?? ""} onChange={(e) => set("channel_id")(e.target.value ? Number(e.target.value) : null)} className={input}>
            <option value="">Sem canal</option>
            {channels.map((c) => <option key={c.id} value={c.id}>{c.name}</option>)}
          </select>
        </Field>
        <Field label="Nicho"><input value={m.niche} onChange={(e) => set("niche")(e.target.value)} placeholder="ex.: mistérios históricos" className={input} /></Field>
        <Field label="Idioma"><input value={m.language} onChange={(e) => set("language")(e.target.value)} placeholder="pt-BR" className={input} /></Field>
        <Field label="Voz (Edge TTS)">
          <input list="voices" value={m.voice} onChange={(e) => set("voice")(e.target.value)} className={input} />
          <datalist id="voices">{VOICES.map((v) => <option key={v} value={v} />)}</datalist>
        </Field>
        <Field label="Formato">
          <Segmented options={FORMATS} value={m.format} onChange={(v) => set("format")(v as Mold["format"])} />
        </Field>
        <Field label="Tom"><input value={m.tone} onChange={(e) => set("tone")(e.target.value)} placeholder="ex.: sombrio, narrativo, suspense" className={input} /></Field>
        <Field label="Estilo de edição" wide>
          <div className="grid grid-cols-3 gap-2">
            {STYLES.map((s) => (
              <button type="button" key={s.id} onClick={() => set("style")(s.id)}
                className={`rounded-md border px-3 py-2 text-left text-[12px] ${m.style === s.id ? "border-chroma/60 bg-chroma/10 text-white" : "border-line text-mute hover:text-white"}`}>
                {s.label}
              </button>
            ))}
          </div>
        </Field>
        <Field label="Instruções do roteiro" wide>
          <textarea value={m.base_prompt} onChange={(e) => set("base_prompt")(e.target.value)} rows={5}
            placeholder="Estrutura, gancho nos primeiros 5s, público-alvo, o que evitar…" className={`${input} resize-y`} />
        </Field>
        <Field label="Regras de título"><textarea value={m.title_rules} onChange={(e) => set("title_rules")(e.target.value)} rows={3} placeholder="ex.: até 60 caracteres, curiosidade, sem clickbait falso" className={`${input} resize-y`} /></Field>
        <Field label="Regras de thumbnail"><textarea value={m.thumb_rules} onChange={(e) => set("thumb_rules")(e.target.value)} rows={3} placeholder="ex.: 3 palavras, alto contraste, rosto em close" className={`${input} resize-y`} /></Field>
      </div>
    </form>
  );
}

function Field({ label, children, wide }: { label: string; children: ReactNode; wide?: boolean }) {
  return (
    <label className={`flex flex-col gap-1.5 ${wide ? "col-span-2" : ""}`}>
      <span className="text-[12px] text-mute">{label}</span>
      {children}
    </label>
  );
}

function Segmented({ options, value, onChange }: { options: { id: string; label: string }[]; value: string; onChange: (v: string) => void }) {
  return (
    <div className="flex rounded-md border border-line p-0.5">
      {options.map((o) => (
        <button type="button" key={o.id} onClick={() => onChange(o.id)}
          className={`flex-1 rounded px-2 py-1 text-[12px] ${value === o.id ? "bg-raised text-white" : "text-mute hover:text-white"}`}>
          {o.label}
        </button>
      ))}
    </div>
  );
}
