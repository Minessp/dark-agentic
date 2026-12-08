import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Radar, Wand2 } from "lucide-react";
import { useState } from "react";
import { Button, Empty, ErrorNote, fmt, Header, input } from "../ui";
import type { Mold } from "./Moldes";

type Idea = { id: number; niche: string; video_id: string; title: string; channel_title: string; views: number; outlier_x: number | null };

export default function Ideias({ onProduced }: { onProduced: () => void }) {
  const qc = useQueryClient();
  const [niche, setNiche] = useState("");
  const [filter, setFilter] = useState<string | null>(null);
  const niches = useQuery({ queryKey: ["niches"], queryFn: () => invoke<string[]>("list_niches") });
  const ideas = useQuery({ queryKey: ["ideas", filter], queryFn: () => invoke<Idea[]>("list_ideas", { niche: filter }) });
  const molds = useQuery({ queryKey: ["molds"], queryFn: () => invoke<Mold[]>("list_molds") });

  const hunt = useMutation({
    mutationFn: (n: string) => invoke<Idea[]>("hunt_ideas", { niche: n, count: 30 }),
    onSuccess: (_, n) => { setFilter(n); qc.invalidateQueries({ queryKey: ["ideas"] }); qc.invalidateQueries({ queryKey: ["niches"] }); },
  });

  return (
    <div className="flex h-full flex-col">
      <Header title="Caça de ideias" sub="Vídeos que performaram muito acima da média do próprio canal (outliers).">
        <form onSubmit={(e) => { e.preventDefault(); if (niche.trim()) hunt.mutate(niche.trim()); }} className="flex gap-2">
          <input className={`${input} w-72`} value={niche} onChange={(e) => setNiche(e.target.value)} placeholder="Nicho, em qualquer idioma" />
          <Button variant="primary" busy={hunt.isPending} disabled={!niche.trim()}><Radar size={14} /> Caçar</Button>
        </form>
      </Header>
      {!!niches.data?.length && (
        <div className="flex flex-wrap gap-1.5 border-b border-line px-7 py-2.5">
          {[null, ...niches.data].map((n) => (
            <button key={n ?? "all"} onClick={() => setFilter(n)} className={`rounded-full px-2.5 py-0.5 text-[12px] ${filter === n ? "bg-raised text-white" : "text-mute hover:text-white"}`}>
              {n ?? "Todos"}
            </button>
          ))}
        </div>
      )}
      <div className="flex-1 overflow-y-auto px-7 py-5">
        <ErrorNote error={hunt.error} />
        {hunt.isPending && <p className="mb-4 text-[13px] text-mute">Buscando vídeos e comparando com a média de cada canal… (cerca de 30 s)</p>}
        {ideas.data?.length === 0 && !hunt.isPending && <Empty>Digite um nicho e clique em Caçar.</Empty>}
        <div className="grid grid-cols-[repeat(auto-fill,minmax(260px,1fr))] gap-4">
          {ideas.data?.map((i) => <Card key={i.id} idea={i} molds={molds.data ?? []} onProduced={onProduced} />)}
        </div>
      </div>
    </div>
  );
}

function Card({ idea, molds, onProduced }: { idea: Idea; molds: Mold[]; onProduced: () => void }) {
  const [mold, setMold] = useState<number | "">("");
  const produce = useMutation({ mutationFn: () => invoke("create_videos", { moldId: mold, ideaId: idea.id, topic: null, count: 1 }), onSuccess: onProduced });
  const x = idea.outlier_x;
  const hot = x != null && x >= 3;

  return (
    <article className="flex flex-col overflow-hidden rounded-lg border border-line bg-panel">
      <button onClick={() => openUrl(`https://www.youtube.com/watch?v=${idea.video_id}`)} className="relative aspect-video bg-raised">
        <img src={`https://i.ytimg.com/vi/${idea.video_id}/mqdefault.jpg`} className="size-full object-cover" alt="" loading="lazy" />
        {x != null && (
          <span className={`absolute top-2 left-2 rounded px-1.5 py-0.5 font-mono text-[12px] font-semibold ${hot ? "bg-chroma text-ink" : "bg-black/70 text-white"}`}>
            {x.toFixed(1)}x
          </span>
        )}
      </button>
      <div className="flex flex-1 flex-col gap-1 p-3">
        <h3 className="line-clamp-2 text-[13px] leading-snug select-text">{idea.title}</h3>
        <p className="text-[12px] text-mute">{idea.channel_title} · {fmt(idea.views)} views</p>
        <div className="mt-auto flex gap-1.5 pt-2">
          <select className={`${input} min-w-0 flex-1 py-1 text-[12px]`} value={mold} onChange={(e) => setMold(e.target.value ? Number(e.target.value) : "")}>
            <option value="">{molds.length ? "Escolha um molde" : "Crie um molde antes"}</option>
            {molds.map((m) => <option key={m.id} value={m.id}>{m.name}</option>)}
          </select>
          <Button variant="primary" className="px-2 py-1 text-[12px]" disabled={mold === ""} busy={produce.isPending} onClick={() => produce.mutate()}>
            <Wand2 size={13} /> Produzir
          </Button>
        </div>
        {produce.error && <p className="text-[12px] text-danger">{String(produce.error)}</p>}
      </div>
    </article>
  );
}
