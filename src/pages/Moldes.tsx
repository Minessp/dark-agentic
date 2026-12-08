import { invoke } from "@tauri-apps/api/core";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowLeft, Plus, Trash2 } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { Button, Empty, ErrorNote, input } from "../ui";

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
  id: 0,
  channel_id: null,
  name: "",
  niche: "",
  language: "pt-BR",
  tone: "",
  voice: "pt-BR-AntonioNeural",
  format: "both",
  style: "dinamico",
  base_prompt: "",
  title_rules: "",
  thumb_rules: "",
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
const VOICES = [
  "pt-BR-AntonioNeural",
  "pt-BR-FranciscaNeural",
  "pt-BR-ThalitaMultilingualNeural",
  "en-US-AndrewMultilingualNeural",
  "en-US-AvaMultilingualNeural",
  "es-ES-AlvaroNeural",
  "es-MX-DaliaNeural",
];

export default function Moldes() {
  const qc = useQueryClient();
  const channels = useQuery({ queryKey: ["channels"], queryFn: () => invoke<Channel[]>("list_channels") });
  const molds = useQuery({ queryKey: ["molds"], queryFn: () => invoke<Mold[]>("list_molds") });
  const [edit, setEdit] = useState<Mold | null>(null);
  const [newChannel, setNewChannel] = useState("");

  const refresh = () => qc.invalidateQueries({ queryKey: ["channels"] }).then(() => qc.invalidateQueries({ queryKey: ["molds"] }));
  const addChannel = useMutation({
    mutationFn: (name: string) => invoke<number>("create_channel", { name, handle: null }),
    onSuccess: () => {
      setNewChannel("");
      refresh();
    },
  });
  const delChannel = useMutation({ mutationFn: (id: number) => invoke("delete_channel", { id }), onSuccess: refresh });

  const byChannel = (cid: number | null) => (molds.data ?? []).filter((m) => m.channel_id === cid);
  const loose = byChannel(null);

  return (
    <div className="flex h-full flex-col md:flex-row">
      {/* On narrow screens, show the list when nothing is being edited; on md+, always show as sidebar */}
      <aside
        className={`${
          edit ? "hidden md:flex" : "flex"
        } w-full shrink-0 flex-col border-b border-line bg-panel/40 md:w-60 md:border-r md:border-b-0 lg:w-72`}
      >
        <div className="flex items-center justify-between px-4 pt-5 pb-3">
          <h1 className="font-display text-[16px] font-semibold tracking-[-0.02em] text-fg">Moldes</h1>
          <Button variant="primary" className="px-2 py-1 text-[12px]" onClick={() => setEdit({ ...EMPTY })}>
            <Plus size={13} strokeWidth={2.5} /> Molde
          </Button>
        </div>
        <div className="flex-1 overflow-y-auto px-2 pb-3">
          {channels.data?.map((c) => (
            <Group key={c.id} title={c.name} onDelete={() => confirm(`Excluir o canal "${c.name}" e seus moldes?`) && delChannel.mutate(c.id)}>
              {byChannel(c.id).map((m) => (
                <Item key={m.id} m={m} active={edit?.id === m.id} onClick={() => setEdit(m)} />
              ))}
              <button onClick={() => setEdit({ ...EMPTY, channel_id: c.id })} className="w-full px-3 py-1 text-left text-[12px] text-mute/75 hover:text-fg">
                + molde neste canal
              </button>
            </Group>
          ))}
          {loose.length > 0 && (
            <Group title="Sem canal">
              {loose.map((m) => (
                <Item key={m.id} m={m} active={edit?.id === m.id} onClick={() => setEdit(m)} />
              ))}
            </Group>
          )}
        </div>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (newChannel.trim()) addChannel.mutate(newChannel.trim());
          }}
          className="flex gap-1.5 border-t border-line p-3"
        >
          <input value={newChannel} onChange={(e) => setNewChannel(e.target.value)} placeholder="Novo canal" className={`${input} flex-1`} />
          <Button disabled={!newChannel.trim()} className="px-2.5 text-[12px]">
            Criar
          </Button>
        </form>
      </aside>

      <section className={`${edit ? "flex" : "hidden md:flex"} min-w-0 flex-1 flex-col overflow-y-auto`}>
        {edit ? (
          <Editor
            key={edit.id || "new"}
            mold={edit}
            channels={channels.data ?? []}
            onBack={() => setEdit(null)}
            onSaved={(m) => {
              setEdit(m);
              refresh();
            }}
            onDeleted={() => {
              setEdit(null);
              refresh();
            }}
          />
        ) : (
          <Empty>
            Cada canal tem um ou mais moldes: nicho, tom, voz, formato e estilo.
            <br />
            Crie um canal na barra lateral e depois um molde.
          </Empty>
        )}
      </section>
    </div>
  );
}

function Group({ title, children, onDelete }: { title: string; children: ReactNode; onDelete?: () => void }) {
  return (
    <div className="group/g mb-3">
      <div className="flex items-center px-3 py-1 text-[12px] font-medium text-mute">
        <span className="flex-1 truncate">{title}</span>
        {onDelete && (
          <button
            onClick={onDelete}
            aria-label={`Excluir ${title}`}
            className="opacity-70 transition-opacity hover:text-danger md:opacity-0 md:group-hover/g:opacity-100"
          >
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
    <button
      onClick={onClick}
      className={`flex w-full flex-col rounded-md px-3 py-1.5 text-left transition-colors ${
        active ? "bg-raised text-fg" : "text-fg/85 hover:bg-raised/50"
      }`}
    >
      <span className="truncate text-[13px] font-medium">{m.name}</span>
      <span className="truncate text-[11px] text-mute">
        {m.niche || "sem nicho"} · {FORMATS.find((f) => f.id === m.format)?.label}
      </span>
    </button>
  );
}

function Editor({
  mold,
  channels,
  onBack,
  onSaved,
  onDeleted,
}: {
  mold: Mold;
  channels: Channel[];
  onBack: () => void;
  onSaved: (m: Mold) => void;
  onDeleted: () => void;
}) {
  const [m, setM] = useState(mold);
  useEffect(() => setM(mold), [mold]);
  const set =
    <K extends keyof Mold>(k: K) =>
    (v: Mold[K]) =>
      setM((x) => ({ ...x, [k]: v }));

  const save = useMutation({ mutationFn: () => invoke<number>("save_mold", { mold: m }), onSuccess: (id) => onSaved({ ...m, id }) });
  const del = useMutation({ mutationFn: () => invoke("delete_mold", { id: m.id }), onSuccess: onDeleted });

  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        save.mutate();
      }}
      className="mx-auto w-full max-w-2xl px-4 py-5 sm:px-6 lg:px-8 lg:py-7"
    >
      <button
        type="button"
        onClick={onBack}
        className="mb-3 inline-flex items-center gap-1.5 text-[12px] text-mute hover:text-fg md:hidden"
      >
        <ArrowLeft size={13} /> Voltar aos moldes
      </button>

      <div className="mb-6 flex flex-wrap items-center gap-3">
        <input
          value={m.name}
          onChange={(e) => set("name")(e.target.value)}
          placeholder="Nome do molde"
          autoFocus={!m.id}
          className="min-w-44 flex-1 bg-transparent text-[20px] font-semibold tracking-[-0.02em] text-fg outline-none placeholder:text-mute/75"
        />
        <div className="flex items-center gap-2">
          {m.id > 0 && (
            <Button
              type="button"
              variant="ghost"
              onClick={() => confirm("Excluir este molde?") && del.mutate()}
              aria-label="Excluir molde"
              className="px-2 hover:text-danger"
            >
              <Trash2 size={15} />
            </Button>
          )}
          <Button variant="primary" disabled={!m.name.trim()} busy={save.isPending}>
            {save.isPending ? "Salvando…" : "Salvar"}
          </Button>
        </div>
      </div>

      <div className="mb-4">
        <ErrorNote error={save.error ?? del.error} />
      </div>

      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <Field label="Canal">
          <select value={m.channel_id ?? ""} onChange={(e) => set("channel_id")(e.target.value ? Number(e.target.value) : null)} className={input}>
            <option value="">Sem canal</option>
            {channels.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name}
              </option>
            ))}
          </select>
        </Field>
        <Field label="Nicho">
          <input value={m.niche} onChange={(e) => set("niche")(e.target.value)} placeholder="ex.: mistérios históricos" className={input} />
        </Field>
        <Field label="Idioma">
          <input value={m.language} onChange={(e) => set("language")(e.target.value)} placeholder="pt-BR" className={input} />
        </Field>
        <Field label="Voz (Edge TTS)">
          <input list="voices" value={m.voice} onChange={(e) => set("voice")(e.target.value)} className={input} />
          <datalist id="voices">
            {VOICES.map((v) => (
              <option key={v} value={v} />
            ))}
          </datalist>
        </Field>
        <Field label="Formato">
          <Segmented options={FORMATS} value={m.format} onChange={(v) => set("format")(v as Mold["format"])} />
        </Field>
        <Field label="Tom">
          <input value={m.tone} onChange={(e) => set("tone")(e.target.value)} placeholder="ex.: sombrio, narrativo, suspense" className={input} />
        </Field>
        <Field label="Estilo de edição" wide>
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
            {STYLES.map((s) => (
              <button
                type="button"
                key={s.id}
                onClick={() => set("style")(s.id)}
                className={`rounded-md border px-3 py-2 text-left text-[12px] transition-colors ${
                  m.style === s.id ? "border-ember/60 bg-ember/12 text-fg" : "border-line text-mute hover:text-fg"
                }`}
              >
                {s.label}
              </button>
            ))}
          </div>
        </Field>
        <Field label="Instruções do roteiro" wide>
          <textarea
            value={m.base_prompt}
            onChange={(e) => set("base_prompt")(e.target.value)}
            rows={5}
            placeholder="Estrutura, gancho nos primeiros 5s, público-alvo, o que evitar…"
            className={`${input} resize-y`}
          />
        </Field>
        <Field label="Regras de título">
          <textarea
            value={m.title_rules}
            onChange={(e) => set("title_rules")(e.target.value)}
            rows={3}
            placeholder="ex.: até 60 caracteres, curiosidade, sem clickbait falso"
            className={`${input} resize-y`}
          />
        </Field>
        <Field label="Regras de thumbnail">
          <textarea
            value={m.thumb_rules}
            onChange={(e) => set("thumb_rules")(e.target.value)}
            rows={3}
            placeholder="ex.: 3 palavras, alto contraste, rosto em close"
            className={`${input} resize-y`}
          />
        </Field>
      </div>
    </form>
  );
}

function Field({ label, children, wide }: { label: string; children: ReactNode; wide?: boolean }) {
  return (
    <label className={`flex flex-col gap-1.5 ${wide ? "sm:col-span-2" : ""}`}>
      <span className="text-[12px] text-mute">{label}</span>
      {children}
    </label>
  );
}

function Segmented({ options, value, onChange }: { options: { id: string; label: string }[]; value: string; onChange: (v: string) => void }) {
  return (
    <div className="flex rounded-md border border-line bg-ink p-0.5">
      {options.map((o) => (
        <button
          type="button"
          key={o.id}
          onClick={() => onChange(o.id)}
          className={`flex-1 rounded px-2 py-1 text-[12px] transition-colors ${
            value === o.id ? "bg-raised font-medium text-fg" : "text-mute hover:text-fg"
          }`}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}
