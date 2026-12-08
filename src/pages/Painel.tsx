import { invoke } from "@tauri-apps/api/core";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { RefreshCw } from "lucide-react";
import { useState } from "react";
import { Button, Empty, ErrorNote, fmt, Header } from "../ui";

type Stats = {
  id: number;
  name: string;
  subscribers: number | null;
  views: number;
  watch_hours: number;
  subs_gained: number;
  revenue: number;
  daily: [string, number, number][];
  scheduled: number;
  published: number;
};

const usd = (n: number) => n.toLocaleString("pt-BR", { style: "currency", currency: "USD" });

export default function Painel() {
  const qc = useQueryClient();
  const data = useQuery({ queryKey: ["dashboard"], queryFn: () => invoke<Stats[]>("dashboard") });
  const sync = useMutation({
    mutationFn: () => invoke<string[]>("sync_analytics"),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["dashboard"] }),
  });
  const rows = data.data ?? [];
  const sum = (k: "views" | "watch_hours" | "subs_gained" | "revenue") => rows.reduce((a, r) => a + r[k], 0);

  return (
    <div className="flex h-full flex-col">
      <Header title="Painel" sub="Últimos 28 dias, todos os canais conectados.">
        <Button onClick={() => sync.mutate()} busy={sync.isPending}><RefreshCw size={14} /> Sincronizar</Button>
      </Header>
      <div className="flex-1 overflow-y-auto px-7 py-6">
        <ErrorNote error={sync.error} />
        {!!sync.data?.length && <ErrorNote error={sync.data.join("\n")} />}
        <div className="mb-8 grid grid-cols-4 gap-3">
          <Tile label="Receita estimada" value={usd(sum("revenue"))} />
          <Tile label="Views" value={fmt(sum("views"))} />
          <Tile label="Horas assistidas" value={fmt(Math.round(sum("watch_hours")))} />
          <Tile label="Inscritos ganhos" value={fmt(sum("subs_gained"))} />
        </div>
        {rows.length === 0 ? (
          <Empty>Conecte um canal em Canais e clique em Sincronizar.</Empty>
        ) : (
          <div className="grid grid-cols-[repeat(auto-fill,minmax(380px,1fr))] gap-4">
            {rows.map((r) => <ChannelCard key={r.id} s={r} />)}
          </div>
        )}
      </div>
    </div>
  );
}

function Tile({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-lg border border-line bg-panel px-4 py-3">
      <div className="text-[12px] text-mute">{label}</div>
      <div className="mt-1 text-2xl font-semibold tracking-tight tabular-nums">{value}</div>
    </div>
  );
}

function ChannelCard({ s }: { s: Stats }) {
  return (
    <article className="rounded-lg border border-line bg-panel p-4">
      <div className="mb-3 flex items-baseline justify-between gap-2">
        <h3 className="truncate text-[14px] font-medium">{s.name}</h3>
        <span className="shrink-0 text-[12px] text-mute">{s.subscribers != null ? `${fmt(s.subscribers)} inscritos` : "sem dados"}</span>
      </div>
      <dl className="mb-4 grid grid-cols-4 gap-2 text-[12px]">
        {[["Views", fmt(s.views)], ["Horas", fmt(Math.round(s.watch_hours))], ["Receita", usd(s.revenue)], ["Agendados", String(s.scheduled)]].map(([k, v]) => (
          <div key={k}>
            <dt className="text-mute">{k}</dt>
            <dd className="text-[14px] tabular-nums">{v}</dd>
          </div>
        ))}
      </dl>
      <DailyViews daily={s.daily} />
    </article>
  );
}

/// Single series, so no legend; hover shows the day.
function DailyViews({ daily }: { daily: Stats["daily"] }) {
  const [hover, setHover] = useState<number | null>(null);
  if (daily.length === 0) return <div className="grid h-24 place-items-center text-[12px] text-mute">Sem dados diários ainda</div>;
  const max = Math.max(1, ...daily.map((d) => d[1]));
  const h = hover != null ? daily[hover] : null;
  return (
    <figure>
      <figcaption className="mb-1 flex justify-between text-[11px] text-mute tabular-nums">
        <span>Views por dia</span>
        <span>{h ? `${new Date(h[0] + "T12:00").toLocaleDateString("pt-BR", { day: "2-digit", month: "short" })}: ${fmt(h[1])} views` : `máx. ${fmt(max)}`}</span>
      </figcaption>
      <div className="flex h-24 items-end gap-[2px] border-b border-line" onMouseLeave={() => setHover(null)}>
        {daily.map(([day, views], i) => (
          <div key={day} className="flex h-full flex-1 items-end" onMouseEnter={() => setHover(i)} aria-label={`${day}: ${views} views`}>
            <div
              className={`w-full rounded-t-[4px] ${hover === i ? "brightness-125" : ""}`}
              style={{ height: `${Math.max(2, (views / max) * 100)}%`, background: "var(--color-chroma)" }}
            />
          </div>
        ))}
      </div>
    </figure>
  );
}
