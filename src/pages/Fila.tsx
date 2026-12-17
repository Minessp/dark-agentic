import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Calendar, CalendarClock, ChevronLeft, ChevronRight, Clock, ExternalLink, Send } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Button, Empty, fileUrl, Header, listVideos, SectionHeading, type Video } from "../ui";

/// Next day at 18:00 local, as the value a datetime-local input expects.
function defaultSlot(offsetDays: number) {
  const d = new Date();
  d.setDate(d.getDate() + 1 + offsetDays);
  d.setHours(18, 0, 0, 0);
  return toLocalInput(d);
}
const toLocalInput = (d: Date) => new Date(d.getTime() - d.getTimezoneOffset() * 60000).toISOString().slice(0, 16);

const ACTIVE_STATUSES = new Set(["idea", "script", "voice", "visuals", "render", "thumb"]);

export default function Fila() {
  const videos = useQuery({
    queryKey: ["videos"],
    queryFn: listVideos,
    refetchInterval: (q) =>
      q.state.data?.some(
        (v) => ACTIVE_STATUSES.has(v.status) || v.progress.startsWith("Enviando") || v.progress === "Na fila de upload",
      )
        ? 1500
        : false,
  });
  const all = videos.data ?? [];
  const ready = all.filter((v) => v.status === "ready");
  const done = all
    .filter((v) => v.status === "scheduled" || v.status === "published")
    .sort((a, b) => (b.publish_at ?? "").localeCompare(a.publish_at ?? ""));

  return (
    <div className="flex h-full flex-col">
      <Header title="Fila de publicação" sub="O YouTube publica na data marcada; o Hub não precisa estar aberto." />
      <div className="flex-1 overflow-y-auto px-4 py-5 sm:px-6 lg:px-7">
        <SectionHeading className="mb-2.5">Prontos para publicar ({ready.length})</SectionHeading>
        {ready.length === 0 ? (
          <Empty>Nenhum vídeo pronto. Os vídeos aparecem aqui quando a Produção termina.</Empty>
        ) : (
          <ul className="mb-8 divide-y divide-line rounded-lg border border-line bg-panel">
            {ready.map((v, i) => (
              <ReadyRow key={v.id} v={v} slot={defaultSlot(i)} />
            ))}
          </ul>
        )}
        <SectionHeading className="mb-2.5">Agendados e publicados ({done.length})</SectionHeading>
        <ul className="divide-y divide-line rounded-lg border border-line bg-panel">
          {done.map((v) => (
            <li key={v.id} className="flex flex-wrap items-center gap-x-3 gap-y-1.5 px-4 py-2.5 sm:flex-nowrap">
              <span className={`w-20 shrink-0 font-mono text-[11.5px] ${v.status === "published" ? "text-success" : "text-fg/80"}`}>
                {v.status === "published" ? "Publicado" : "Agendado"}
              </span>
              <span className="min-w-0 flex-1 basis-48 truncate text-[13px] font-medium text-fg">{v.title}</span>
              <span className="truncate text-[12px] text-mute">{v.channel_name}</span>
              <span className="shrink-0 font-mono text-[12px] text-mute tabular-nums sm:w-36 sm:text-right">
                {v.publish_at ? new Date(v.publish_at).toLocaleString("pt-BR", { dateStyle: "short", timeStyle: "short" }) : "agora"}
              </span>
              {v.youtube_video_id && (
                <button
                  onClick={() => openUrl(`https://studio.youtube.com/video/${v.youtube_video_id}/edit`)}
                  className="shrink-0 text-mute hover:text-fg"
                  aria-label="Abrir no Studio"
                >
                  <ExternalLink size={13} />
                </button>
              )}
            </li>
          ))}
          {done.length === 0 && <li className="px-4 py-3 text-[13px] text-mute">Nada ainda.</li>}
        </ul>
      </div>
    </div>
  );
}

function ReadyRow({ v, slot }: { v: Video; slot: string }) {
  const qc = useQueryClient();
  const [at, setAt] = useState(slot);
  const publish = useMutation({
    mutationFn: (when: string | null) => invoke("publish_video", { videoId: v.id, publishAt: when ? new Date(when).toISOString() : null }),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["videos"] }),
  });
  const uploading = v.progress.startsWith("Enviando") || v.progress === "Na fila de upload";

  return (
    <li className="flex flex-col gap-3 px-4 py-3.5 lg:flex-row lg:items-center">
      <div className="flex min-w-0 flex-1 items-center gap-3">
        <div className="aspect-video w-20 shrink-0 overflow-hidden rounded bg-raised sm:w-24">
          {v.thumb && <img src={fileUrl(v.thumb)} className="size-full object-cover" alt="" />}
        </div>
        <div className="min-w-0 flex-1">
          <div className="truncate text-[13.5px] font-medium text-fg">{v.title}</div>
          <div className="truncate text-[12px] text-mute">
            {v.format === "short" ? "Short" : "Long"} · {v.channel_name ?? <span className="text-danger">molde sem canal</span>}
          </div>
          {(v.progress || v.error || publish.error) && (
            <div className={`truncate text-[12px] ${v.error || publish.error ? "text-danger" : "text-mute"}`}>
              {String(publish.error ?? v.error ?? v.progress)}
            </div>
          )}
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-2 lg:shrink-0">
        <SchedulePicker value={at} onChange={setAt} disabled={uploading} />
        <Button variant="primary" busy={uploading || publish.isPending} disabled={!v.channel_id} onClick={() => publish.mutate(at)}>
          <CalendarClock size={13} /> Agendar
        </Button>
        <Button disabled={!v.channel_id || uploading} onClick={() => confirm("Publicar agora como público?") && publish.mutate(null)}>
          <Send size={13} /> Agora
        </Button>
      </div>
    </li>
  );
}

const WEEKDAYS = ["D", "S", "T", "Q", "Q", "S", "S"];
const QUICK_TIMES = ["12:00", "15:00", "18:00", "20:00", "21:00"];

function SchedulePicker({ value, onChange, disabled }: { value: string; onChange: (v: string) => void; disabled?: boolean }) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const parsed = new Date(value);
  const selected = Number.isNaN(parsed.getTime()) ? new Date() : parsed;
  const [view, setView] = useState(() => new Date(selected.getFullYear(), selected.getMonth(), 1));

  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  const year = view.getFullYear();
  const month = view.getMonth();
  const firstDow = new Date(year, month, 1).getDay();
  const daysInMonth = new Date(year, month + 1, 0).getDate();
  const cells: (number | null)[] = [...Array(firstDow).fill(null), ...Array.from({ length: daysInMonth }, (_, i) => i + 1)];

  const today = new Date();
  const isSameDay = (a: Date, b: Date) =>
    a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();

  const pickDay = (day: number) => {
    const next = new Date(selected);
    next.setFullYear(year, month, day);
    onChange(toLocalInput(next));
  };

  const setTime = (hh: number, mm: number) => {
    const next = new Date(selected);
    next.setHours(hh, mm, 0, 0);
    onChange(toLocalInput(next));
  };

  const quickOffset = (days: number) => {
    const next = new Date();
    next.setDate(next.getDate() + days);
    next.setHours(18, 0, 0, 0);
    setView(new Date(next.getFullYear(), next.getMonth(), 1));
    onChange(toLocalInput(next));
  };

  const hh = String(selected.getHours()).padStart(2, "0");
  const mm = String(selected.getMinutes()).padStart(2, "0");
  const label = selected.toLocaleDateString("pt-BR", { weekday: "short", day: "2-digit", month: "short" }).replace(".", "");

  return (
    <div ref={rootRef} className="relative">
      <button
        type="button"
        disabled={disabled}
        onClick={() => setOpen((o) => !o)}
        className="inline-flex h-8 items-center gap-2 rounded-md border border-line bg-raised px-2.5 text-[12px] text-fg transition hover:border-fg/35 disabled:opacity-50"
      >
        <Calendar size={13} className="text-ember" />
        <span className="capitalize">{label}</span>
        <span className="text-mute">·</span>
        <span className="font-mono tabular-nums text-fg/90">{hh}:{mm}</span>
      </button>

      {open && (
        <div className="absolute right-0 z-50 mt-1.5 w-72 rounded-xl border border-line bg-panel p-3 shadow-2xl">
          <div className="mb-2.5 flex items-center gap-1.5">
            {[
              { label: "Amanhã 18h", days: 1 },
              { label: "+2 dias", days: 2 },
              { label: "+7 dias", days: 7 },
            ].map((q) => (
              <button
                key={q.label}
                type="button"
                onClick={() => quickOffset(q.days)}
                className="flex-1 rounded-md border border-line bg-raised/70 px-2 py-1 text-[11px] text-mute transition hover:border-ember/50 hover:text-fg"
              >
                {q.label}
              </button>
            ))}
          </div>

          <div className="mb-2 flex items-center justify-between">
            <button
              type="button"
              onClick={() => setView(new Date(year, month - 1, 1))}
              className="rounded p-1 text-mute hover:bg-raised hover:text-fg"
              aria-label="Mês anterior"
            >
              <ChevronLeft size={14} />
            </button>
            <span className="text-[12.5px] font-semibold capitalize text-fg">
              {view.toLocaleDateString("pt-BR", { month: "long", year: "numeric" })}
            </span>
            <button
              type="button"
              onClick={() => setView(new Date(year, month + 1, 1))}
              className="rounded p-1 text-mute hover:bg-raised hover:text-fg"
              aria-label="Próximo mês"
            >
              <ChevronRight size={14} />
            </button>
          </div>

          <div className="mb-1 grid grid-cols-7 text-center text-[10.5px] font-medium text-mute">
            {WEEKDAYS.map((w, i) => (
              <span key={i} className="py-1">{w}</span>
            ))}
          </div>

          <div className="grid grid-cols-7 gap-0.5 text-center">
            {cells.map((day, idx) => {
              if (!day) return <span key={idx} />;
              const cellDate = new Date(year, month, day);
              const isSel = isSameDay(cellDate, selected);
              const isToday = isSameDay(cellDate, today);
              return (
                <button
                  key={idx}
                  type="button"
                  onClick={() => pickDay(day)}
                  className={`h-7 rounded-md text-[12px] tabular-nums transition ${
                    isSel
                      ? "bg-ember font-semibold text-white"
                      : isToday
                        ? "border border-ember/50 text-ember hover:bg-raised"
                        : "text-fg/85 hover:bg-raised"
                  }`}
                >
                  {day}
                </button>
              );
            })}
          </div>

          <div className="mt-3 border-t border-line pt-2.5">
            <div className="mb-2 flex items-center justify-between gap-2">
              <span className="inline-flex items-center gap-1 text-[11px] text-mute">
                <Clock size={12} /> Horário
              </span>
              <div className="flex items-center gap-1 font-mono text-[12px]">
                <select
                  value={selected.getHours()}
                  onChange={(e) => setTime(Number(e.target.value), selected.getMinutes())}
                  className="rounded border border-line bg-raised px-1.5 py-0.5 text-fg outline-none focus:border-ember"
                >
                  {Array.from({ length: 24 }, (_, h) => (
                    <option key={h} value={h}>{String(h).padStart(2, "0")}</option>
                  ))}
                </select>
                <span className="text-mute">:</span>
                <select
                  value={selected.getMinutes()}
                  onChange={(e) => setTime(selected.getHours(), Number(e.target.value))}
                  className="rounded border border-line bg-raised px-1.5 py-0.5 text-fg outline-none focus:border-ember"
                >
                  {[0, 15, 30, 45].map((m) => (
                    <option key={m} value={m}>{String(m).padStart(2, "0")}</option>
                  ))}
                </select>
              </div>
            </div>
            <div className="flex flex-wrap gap-1">
              {QUICK_TIMES.map((t) => {
                const [qh, qm] = t.split(":").map(Number);
                const active = selected.getHours() === qh && selected.getMinutes() === qm;
                return (
                  <button
                    key={t}
                    type="button"
                    onClick={() => setTime(qh, qm)}
                    className={`rounded px-2 py-0.5 font-mono text-[11px] transition ${
                      active ? "bg-ember/20 text-ember" : "bg-raised text-mute hover:text-fg"
                    }`}
                  >
                    {t}
                  </button>
                );
              })}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
