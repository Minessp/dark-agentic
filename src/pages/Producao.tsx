import { invoke } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { FolderOpen, Plus, RotateCcw, Trash2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { Button, Empty, ErrorNote, fileUrl, Header, input, listVideos, STATUS_LABEL, type Video } from "../ui";
import type { Mold } from "./Moldes";

const STEPS: Video["status"][] = ["script", "voice", "visuals", "render", "thumb", "ready"];
const IN_PROGRESS = ["idea", "script", "voice", "visuals", "render", "thumb"];

export default function Producao() {
  const videos = useQuery({
    queryKey: ["videos"],
    queryFn: listVideos,
    refetchInterval: (q) => (q.state.data?.some((v) => IN_PROGRESS.includes(v.status)) ? 1500 : false),
  });
  const [sel, setSel] = useState<number | null>(null);
  const [creating, setCreating] = useState(false);
  const list = (videos.data ?? []).filter((v) => !["scheduled", "published"].includes(v.status));
  const current = list.find((v) => v.id === sel);

  useEffect(() => {
    if (!current) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setSel(null);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [current]);

  return (
    <div className="flex h-full flex-col">
      <Header title="Produção" sub="Roteiro, narração, imagens, render e thumbnail, um vídeo por vez.">
        <Button variant="primary" onClick={() => setCreating(!creating)}>
          <Plus size={14} /> Novo vídeo
        </Button>
      </Header>
      {creating && <NewVideo onDone={() => setCreating(false)} />}
      <div className="relative flex min-h-0 flex-1">
        <div className="min-w-0 flex-1 overflow-y-auto">
          {list.length === 0 ? (
            <Empty>Nenhum vídeo em produção. Use Novo vídeo, ou Produzir numa ideia.</Empty>
          ) : (
            <ul className="divide-y divide-line">
              {list.map((v) => (
                <Row key={v.id} v={v} active={v.id === sel} onClick={() => setSel(v.id === sel ? null : v.id)} />
              ))}
            </ul>
          )}
        </div>
        {current && (
          <>
            <button
              aria-label="Fechar detalhes"
              onClick={() => setSel(null)}
              className="fixed inset-0 z-20 bg-black/55 xl:hidden"
            />
            <Detail key={current.id} v={current} onClose={() => setSel(null)} />
          </>
        )}
      </div>
    </div>
  );
}

function NewVideo({ onDone }: { onDone: () => void }) {
  const qc = useQueryClient();
  const molds = useQuery({ queryKey: ["molds"], queryFn: () => invoke<Mold[]>("list_molds") });
  const [mold, setMold] = useState<number | "">("");
  const [topic, setTopic] = useState("");
  const [count, setCount] = useState(1);
  const create = useMutation({
    mutationFn: () => invoke("create_videos", { moldId: mold, ideaId: null, topic: topic || null, count }),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: ["videos"] });
      onDone();
    },
  });
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        create.mutate();
      }}
      className="flex flex-wrap items-end gap-2.5 border-b border-line bg-panel px-4 py-4 sm:px-6 lg:px-7"
    >
      <label className="flex w-full flex-col gap-1 text-[12px] text-mute sm:w-52">
        Molde
        <select className={input} value={mold} onChange={(e) => setMold(e.target.value ? Number(e.target.value) : "")}>
          <option value="">Escolha</option>
          {molds.data?.map((m) => (
            <option key={m.id} value={m.id}>
              {m.name}
            </option>
          ))}
        </select>
      </label>
      <label className="flex min-w-0 flex-1 basis-56 flex-col gap-1 text-[12px] text-mute">
        Tema (vazio = a IA escolhe dentro do nicho)
        <input className={input} value={topic} onChange={(e) => setTopic(e.target.value)} placeholder="ex.: o desaparecimento do voo MH370" />
      </label>
      <label className="flex w-24 flex-col gap-1 text-[12px] text-mute">
        Quantidade
        <input
          className={`${input} font-mono tabular-nums`}
          type="number"
          min={1}
          max={20}
          value={count}
          onChange={(e) => setCount(Math.max(1, Math.min(20, Number(e.target.value))))}
        />
      </label>
      <div className="flex gap-2">
        <Button variant="primary" busy={create.isPending} disabled={mold === ""}>
          Produzir
        </Button>
        <Button type="button" variant="ghost" onClick={onDone}>
          Cancelar
        </Button>
      </div>
      {create.error && <p className="w-full text-[12px] text-danger">{String(create.error)}</p>}
    </form>
  );
}

function Row({ v, active, onClick }: { v: Video; active: boolean; onClick: () => void }) {
  const idx = STEPS.indexOf(v.status);
  return (
    <li>
      <button
        onClick={onClick}
        className={`flex w-full flex-wrap items-center gap-3 px-4 py-3 text-left transition-colors sm:flex-nowrap sm:gap-4 sm:px-6 lg:px-7 ${
          active ? "bg-raised" : "hover:bg-raised/40"
        }`}
      >
        <div className="aspect-video w-20 shrink-0 overflow-hidden rounded bg-raised sm:w-28">
          {v.thumb && <img src={fileUrl(v.thumb)} className="size-full object-cover" alt="" />}
        </div>
        <div className="min-w-0 flex-1">
          <div className="truncate text-[13.5px] font-medium text-fg">{v.title ?? `Vídeo #${v.id}`}</div>
          <div className="truncate text-[12px] text-mute">
            {v.format === "short" ? "Short" : "Long"} · {v.mold_name ?? "sem molde"}
            {v.channel_name ? ` · ${v.channel_name}` : ""}
          </div>
          {v.status === "failed" ? (
            <div className="truncate text-[12px] text-danger">{v.error}</div>
          ) : v.progress ? (
            <div className="truncate text-[12px] text-mute">{v.progress}</div>
          ) : null}
        </div>
        <div className="flex w-full shrink-0 flex-col gap-1.5 sm:w-36 sm:items-end">
          <span
            className={`font-mono text-[11.5px] ${
              v.status === "ready" ? "text-success" : v.status === "failed" ? "text-danger" : "text-fg/80"
            }`}
          >
            {STATUS_LABEL[v.status]}
          </span>
          <div className="flex w-full gap-0.5">
            {STEPS.map((s, i) => (
              <span
                key={s}
                className={`h-1 flex-1 rounded-full ${
                  v.status === "ready" || i < idx ? "bg-success/75" : i === idx ? "animate-pulse bg-ember" : "bg-line"
                }`}
              />
            ))}
          </div>
        </div>
      </button>
    </li>
  );
}

function Detail({ v, onClose }: { v: Video; onClose: () => void }) {
  const qc = useQueryClient();
  const refresh = () => qc.invalidateQueries({ queryKey: ["videos"] });
  const [title, setTitle] = useState(v.title ?? "");
  const [desc, setDesc] = useState(v.description ?? "");
  const tagsKey = v.tags.join(", ");
  const [tags, setTags] = useState(tagsKey);
  useEffect(() => {
    setTitle(v.title ?? "");
    setDesc(v.description ?? "");
    setTags(tagsKey);
  }, [v.title, v.description, tagsKey]);

  const save = useMutation({
    mutationFn: () =>
      invoke("update_video_meta", {
        id: v.id,
        title,
        description: desc,
        tags: tags
          .split(",")
          .map((t) => t.trim())
          .filter(Boolean),
      }),
    onSuccess: refresh,
  });
  const retry = useMutation({ mutationFn: () => invoke("retry_video", { id: v.id }), onSuccess: refresh });
  const del = useMutation({
    mutationFn: () => invoke("delete_video", { id: v.id }),
    onSuccess: () => {
      refresh();
      onClose();
    },
  });
  const busy = IN_PROGRESS.includes(v.status);

  return (
    <aside
      aria-label="Detalhes do vídeo"
      className="ui-drawer-right fixed inset-y-0 right-0 z-30 flex w-[min(420px,100vw)] shrink-0 flex-col gap-3 overflow-y-auto border-l border-line bg-panel p-5 xl:static xl:z-auto xl:w-[380px] 2xl:w-[420px]"
    >
      <div className="flex items-center justify-between gap-2">
        <h3 className="truncate text-[15px] font-semibold text-fg">{v.title ?? `Vídeo #${v.id}`}</h3>
        <button onClick={onClose} aria-label="Fechar detalhes" className="rounded-md p-1 text-mute hover:bg-raised hover:text-fg">
          <X size={15} />
        </button>
      </div>
      {v.file ? (
        <video src={fileUrl(v.file)} controls className={`w-full rounded-md bg-black ${v.format === "short" ? "mx-auto max-h-[420px] w-auto" : ""}`} />
      ) : (
        <div className="grid aspect-video place-items-center rounded-md bg-raised text-[12px] text-mute">{busy ? v.progress || "Na fila" : "Sem vídeo ainda"}</div>
      )}
      {v.thumb && <img src={fileUrl(v.thumb)} className="w-full rounded-md border border-line" alt="Thumbnail" />}
      <ErrorNote error={v.status === "failed" ? v.error : null} />
      <label className="flex flex-col gap-1 text-[12px] text-mute">
        <span className="flex items-center justify-between">
          <span>Título</span>
          <span className={`font-mono text-[11px] tabular-nums ${title.length > 100 ? "text-danger" : ""}`}>{title.length}/100</span>
        </span>
        <input className={input} value={title} onChange={(e) => setTitle(e.target.value)} />
      </label>
      <label className="flex flex-col gap-1 text-[12px] text-mute">
        Descrição
        <textarea className={`${input} resize-y`} rows={6} value={desc} onChange={(e) => setDesc(e.target.value)} />
      </label>
      <label className="flex flex-col gap-1 text-[12px] text-mute">
        Tags (vírgula)
        <textarea className={`${input} resize-y`} rows={2} value={tags} onChange={(e) => setTags(e.target.value)} />
      </label>
      <div className="flex flex-wrap gap-2">
        <Button variant="primary" onClick={() => save.mutate()} busy={save.isPending}>
          {save.isSuccess ? "Salvo" : "Salvar"}
        </Button>
        {v.status === "failed" && (
          <Button onClick={() => retry.mutate()} busy={retry.isPending}>
            <RotateCcw size={13} /> Retomar
          </Button>
        )}
        {v.file && (
          <Button variant="ghost" onClick={() => revealItemInDir(v.file!)}>
            <FolderOpen size={13} /> Arquivo
          </Button>
        )}
        <Button
          variant="ghost"
          className="ml-auto hover:text-danger"
          disabled={busy}
          onClick={() => confirm("Excluir este vídeo e seus arquivos?") && del.mutate()}
          aria-label="Excluir vídeo"
        >
          <Trash2 size={14} />
        </Button>
      </div>
      <ErrorNote error={save.error ?? del.error} />
      {v.status === "ready" && <p className="text-[12px] text-mute">Pronto. Revise e agende na Fila.</p>}
    </aside>
  );
}
