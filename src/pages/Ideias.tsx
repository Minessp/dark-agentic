import { invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Calendar, Radar, Trash2, Wand2, X } from "lucide-react";
import { useState } from "react";
import { Button, Empty, ErrorNote, fmt, Header, input } from "../ui";
import type { Mold } from "./Moldes";

type Idea = {
  id: number;
  niche: string;
  video_id: string;
  title: string;
  channel_title: string;
  views: number;
  outlier_x: number | null;
  published_at: string | null;
};

type WindowPreset = "30" | "60" | "90" | "180" | "365" | "0" | "custom";

const WINDOW_OPTIONS: { value: WindowPreset; label: string }[] = [
  { value: "30", label: "Último mês (30d)" },
  { value: "60", label: "Até 2 meses (padrão)" },
  { value: "90", label: "Até 3 meses" },
  { value: "180", label: "Até 6 meses" },
  { value: "365", label: "Último ano" },
  { value: "0", label: "Qualquer período" },
  { value: "custom", label: "Personalizado…" },
];

const MIN_VIEWS_OPTIONS = [
  { value: 0, label: "Qualquer view" },
  { value: 5000, label: "5k+ views" },
  { value: 10000, label: "10k+ views (padrão)" },
  { value: 50000, label: "50k+ views" },
  { value: 100000, label: "100k+ views" },
];

function formatPublishedAt(iso: string | null): string | null {
  if (!iso) return null;
  const parsed = new Date(`${iso}T12:00:00`);
  if (Number.isNaN(parsed.getTime())) return iso;
  const days = Math.max(0, Math.round((Date.now() - parsed.getTime()) / 86_400_000));
  if (days === 0) return "hoje";
  if (days === 1) return "há 1 dia";
  if (days < 30) return `há ${days} dias`;
  const months = Math.round(days / 30);
  if (months < 12) return months === 1 ? "há 1 mês" : `há ${months} meses`;
  return parsed.toLocaleDateString("pt-BR", { day: "2-digit", month: "short", year: "numeric" });
}

function periodSummary(days: number): string {
  if (days === 0) return "qualquer período";
  if (days === 60) return "últimos 2 meses";
  if (days % 30 === 0 && days >= 30) {
    const m = days / 30;
    return m === 1 ? "último mês" : `últimos ${m} meses`;
  }
  return `últimos ${days} dias`;
}

export default function Ideias({ onProduced }: { onProduced: () => void }) {
  const qc = useQueryClient();
  const [niche, setNiche] = useState("");
  const [filter, setFilter] = useState<string | null>(null);
  const [preset, setPreset] = useState<WindowPreset>("60");
  const [customMonths, setCustomMonths] = useState(4);
  const [minViews, setMinViews] = useState(10000);

  const maxAgeDays = preset === "custom" ? Math.max(1, Math.min(120, customMonths)) * 30 : Number(preset);

  const niches = useQuery({ queryKey: ["niches"], queryFn: () => invoke<string[]>("list_niches") });
  const ideas = useQuery({
    queryKey: ["ideas", filter, maxAgeDays, minViews],
    queryFn: () => invoke<Idea[]>("list_ideas", { niche: filter, maxAgeDays, minViews }),
  });
  const molds = useQuery({ queryKey: ["molds"], queryFn: () => invoke<Mold[]>("list_molds") });

  const hunt = useMutation({
    mutationFn: (n: string) => invoke<Idea[]>("hunt_ideas", { niche: n, count: 30, maxAgeDays, minViews }),
    onSuccess: (_, n) => {
      setFilter(n);
      qc.invalidateQueries({ queryKey: ["ideas"] });
      qc.invalidateQueries({ queryKey: ["niches"] });
    },
  });

  const deleteNiche = useMutation({
    mutationFn: (n: string) => invoke<number>("delete_niche", { niche: n }),
    onSuccess: (_, n) => {
      if (filter === n) setFilter(null);
      qc.invalidateQueries({ queryKey: ["ideas"] });
      qc.invalidateQueries({ queryKey: ["niches"] });
    },
  });

  const clearNiches = useMutation({
    mutationFn: () => invoke<number>("clear_niches"),
    onSuccess: () => {
      setFilter(null);
      qc.invalidateQueries({ queryKey: ["ideas"] });
      qc.invalidateQueries({ queryKey: ["niches"] });
    },
  });

  async function onClearNiches() {
    if (clearNiches.isPending) return;
    if (!(await ask("Remover todos os nichos e ideias salvas?", { title: "Limpar nichos", kind: "warning" }))) return;
    clearNiches.mutate();
  }

  const minViewsLabel = minViews > 0 ? `+${fmt(minViews)} views ou outlier ≥ 1.5x` : "qualquer contagem de views";

  return (
    <div className="flex h-full flex-col">
      <Header title="Caça de ideias" sub={`Vídeos com ${minViewsLabel}, lançados nos ${periodSummary(maxAgeDays)}.`}>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (niche.trim()) hunt.mutate(niche.trim());
          }}
          className="flex w-full flex-wrap items-center gap-2 sm:w-auto"
        >
          <input
            className={`${input} flex-1 sm:w-52 sm:flex-none lg:w-64`}
            value={niche}
            onChange={(e) => setNiche(e.target.value)}
            placeholder="Nicho ou palavras-chave…"
          />
          <div className="flex flex-1 items-center gap-1.5 sm:flex-none">
            <select
              aria-label="Período máximo de lançamento"
              className={`${input} w-full sm:w-44`}
              value={preset}
              onChange={(e) => setPreset(e.target.value as WindowPreset)}
            >
              {WINDOW_OPTIONS.map((o) => (
                <option key={o.value} value={o.value}>
                  {o.label}
                </option>
              ))}
            </select>
            {preset === "custom" && (
              <label className="flex shrink-0 items-center gap-1 text-[12px] text-mute">
                <input
                  type="number"
                  min={1}
                  max={120}
                  aria-label="Meses"
                  className={`${input} w-16 font-mono tabular-nums`}
                  value={customMonths}
                  onChange={(e) => setCustomMonths(Math.max(1, Math.min(120, Number(e.target.value) || 1)))}
                />
                <span>meses</span>
              </label>
            )}
          </div>
          <select
            aria-label="Mínimo de visualizações"
            className={`${input} w-full sm:w-40`}
            value={minViews}
            onChange={(e) => setMinViews(Number(e.target.value))}
          >
            {MIN_VIEWS_OPTIONS.map((o) => (
              <option key={o.value} value={o.value}>
                {o.label}
              </option>
            ))}
          </select>
          <Button variant="primary" busy={hunt.isPending} disabled={!niche.trim()}>
            <Radar size={14} /> Caçar
          </Button>
        </form>
      </Header>

      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-2.5 sm:px-6 lg:px-7">
        <div className="flex flex-wrap items-center gap-1.5">
          {!!niches.data?.length && (
            <>
              <button
                onClick={() => setFilter(null)}
                className={`rounded-full px-2.5 py-0.5 text-[12px] transition-colors ${
                  filter === null ? "bg-raised font-medium text-fg ring-1 ring-line" : "text-mute hover:text-fg"
                }`}
              >
                Todos
              </button>
              {niches.data.map((n) => (
                <span
                  key={n}
                  className={`inline-flex items-center rounded-full text-[12px] transition-colors ${
                    filter === n ? "bg-raised font-medium text-fg ring-1 ring-line" : "text-mute hover:text-fg"
                  }`}
                >
                  <button onClick={() => setFilter(n)} className="py-0.5 pl-2.5 pr-1">
                    {n}
                  </button>
                  <button
                    type="button"
                    onClick={() => deleteNiche.mutate(n)}
                    disabled={deleteNiche.isPending}
                    title={`Remover nicho ${n}`}
                    aria-label={`Remover nicho ${n}`}
                    className="rounded-r-full py-0.5 pl-0.5 pr-2 text-mute hover:text-danger disabled:opacity-40"
                  >
                    <X size={11} />
                  </button>
                </span>
              ))}
              <button
                type="button"
                onClick={() => void onClearNiches()}
                disabled={clearNiches.isPending}
                className="ml-1 inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11.5px] text-mute transition-colors hover:bg-raised hover:text-danger disabled:opacity-40"
                title="Remover todos os nichos e ideias salvas"
              >
                <Trash2 size={11} /> Limpar nichos
              </button>
            </>
          )}
        </div>
        <div className="flex items-center gap-1.5 text-[12px] text-mute">
          <Calendar size={12} className="text-fg/80" />
          <span>Janela: {periodSummary(maxAgeDays)}</span>
          {filter && (
            <button
              onClick={() => hunt.mutate(filter)}
              disabled={hunt.isPending}
              className="ml-1 text-fg underline decoration-mute underline-offset-2 hover:decoration-fg disabled:opacity-40"
            >
              Caçar novamente
            </button>
          )}
          {maxAgeDays === 60 && (
            <button
              onClick={() => setPreset("180")}
              className="ml-1 text-fg underline decoration-mute underline-offset-2 hover:decoration-fg"
            >
              Ampliar período
            </button>
          )}
        </div>
      </div>

      <div className="flex-1 overflow-y-auto px-4 py-5 sm:px-6 lg:px-7">
        <div className="mb-3">
          <ErrorNote error={hunt.error} />
        </div>
        {hunt.isPending && (
          <p className="mb-4 text-[13px] text-mute">
            Buscando vídeos virais ({periodSummary(maxAgeDays)}) e comparando com a média de cada canal… (cerca de 30 s)
          </p>
        )}
        {ideas.data?.length === 0 && !hunt.isPending && (
          <Empty>
            <div className="flex max-w-md flex-col items-center gap-3">
              <p>
                {filter
                  ? `Nenhum vídeo viral salvo para "${filter}" nos ${periodSummary(maxAgeDays)}.`
                  : `Digite um nicho e clique em Caçar para encontrar vídeos virais (${periodSummary(maxAgeDays)}).`}
              </p>
              <div className="flex flex-wrap justify-center gap-2">
                {filter && (
                  <Button variant="primary" busy={hunt.isPending} onClick={() => hunt.mutate(filter)}>
                    <Radar size={14} /> Caçar agora neste nicho
                  </Button>
                )}
                {maxAgeDays > 0 && (
                  <>
                    <Button onClick={() => setPreset(maxAgeDays < 180 ? "180" : "365")}>
                      Ampliar para {maxAgeDays < 180 ? "6 meses" : "1 ano"}
                    </Button>
                    <Button variant="ghost" onClick={() => setPreset("0")}>
                      Qualquer período
                    </Button>
                  </>
                )}
              </div>
            </div>
          </Empty>
        )}
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-[repeat(auto-fill,minmax(250px,1fr))]">
          {ideas.data?.map((i) => <Card key={i.id} idea={i} molds={molds.data ?? []} onProduced={onProduced} />)}
        </div>
      </div>
    </div>
  );
}

function Card({ idea, molds, onProduced }: { idea: Idea; molds: Mold[]; onProduced: () => void }) {
  const [mold, setMold] = useState<number | "">("");
  const produce = useMutation({
    mutationFn: () => invoke("create_videos", { moldId: mold, ideaId: idea.id, topic: null, count: 1 }),
    onSuccess: onProduced,
  });
  const x = idea.outlier_x;
  const hot = x != null && x >= 3;
  const age = formatPublishedAt(idea.published_at);

  return (
    <article className="flex flex-col overflow-hidden rounded-lg border border-line bg-panel transition-colors hover:border-mute/40">
      <button
        onClick={() => openUrl(`https://www.youtube.com/watch?v=${idea.video_id}`)}
        aria-label={`Abrir "${idea.title}" no YouTube`}
        className="relative aspect-video bg-raised"
      >
        <img src={`https://i.ytimg.com/vi/${idea.video_id}/mqdefault.jpg`} className="size-full object-cover" alt={idea.title} loading="lazy" />
        {x != null && (
          <span
            className={`absolute top-2 left-2 rounded px-1.5 py-0.5 font-mono text-[11px] font-semibold tabular-nums ${
              hot ? "bg-ember text-white" : "bg-black/80 text-fg"
            }`}
          >
            {x.toFixed(1)}x
          </span>
        )}
        {age && (
          <span className="absolute right-2 bottom-2 rounded bg-black/75 px-1.5 py-0.5 font-mono text-[10px] text-fg/90">
            {age}
          </span>
        )}
      </button>
      <div className="flex flex-1 flex-col gap-1 p-3">
        <h3 className="line-clamp-2 text-[13.5px] font-medium leading-snug text-fg select-text">{idea.title}</h3>
        <p className="truncate font-mono text-[11.5px] text-mute tabular-nums">
          {idea.channel_title} · {fmt(idea.views)} views
        </p>
        <div className="mt-auto flex gap-1.5 pt-2.5">
          <select
            className={`${input} min-w-0 flex-1 py-1 text-[12px]`}
            value={mold}
            onChange={(e) => setMold(e.target.value ? Number(e.target.value) : "")}
          >
            <option value="">{molds.length ? "Escolha um molde" : "Crie um molde antes"}</option>
            {molds.map((m) => (
              <option key={m.id} value={m.id}>
                {m.name}
              </option>
            ))}
          </select>
          <Button
            variant="primary"
            className="px-2.5 py-1 text-[12px]"
            disabled={mold === ""}
            busy={produce.isPending}
            onClick={() => produce.mutate()}
          >
            <Wand2 size={13} /> Produzir
          </Button>
        </div>
        {produce.error && <p className="text-[12px] text-danger">{String(produce.error)}</p>}
      </div>
    </article>
  );
}
