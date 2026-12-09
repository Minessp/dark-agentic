import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { CalendarClock, ExternalLink, Send } from "lucide-react";
import { useState } from "react";
import { Button, Empty, fileUrl, Header, input, listVideos, SectionHeading, type Video } from "../ui";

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
        <input
          type="datetime-local"
          className={`${input} w-full font-mono text-[12px] sm:w-48`}
          value={at}
          onChange={(e) => setAt(e.target.value)}
          disabled={uploading}
        />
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
