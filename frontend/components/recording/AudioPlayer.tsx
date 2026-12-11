"use client";

import { useEffect, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Play, Loader2 } from "lucide-react";
import { toast } from "sonner";
import { getRecordingAudioBlobUrl } from "@/lib/api";
import { extractApiError } from "@/lib/utils";

interface AudioPlayerProps {
  meetingId: string;
}

// Response endpoint audio memakai responseType: "blob", sehingga error JSON
// (termasuk 410) dari axios masuk ke `response.data` sebagai Blob, bukan objek.
async function extractBlobApiError(err: unknown, fallback: string): Promise<string> {
  const data = (err as { response?: { data?: unknown } })?.response?.data;
  if (data instanceof Blob) {
    try {
      const parsed = JSON.parse(await data.text());
      if (typeof parsed?.detail === "string" && parsed.detail) {
        return parsed.detail;
      }
    } catch {
      // Bukan JSON — lanjut ke fallback di bawah.
    }
  }
  return extractApiError(err, fallback);
}

// Lazy-load: rekaman bisa sampai 200MB (lihat CLAUDE.md), jadi jangan langsung
// di-download begitu halaman dibuka — tunggu user eksplisit klik dulu.
export default function AudioPlayer({ meetingId }: AudioPlayerProps) {
  const queryClient = useQueryClient();
  const [audioUrl, setAudioUrl] = useState<string | null>(null);
  const [isLoading, setIsLoading] = useState(false);
  const [deletedMessage, setDeletedMessage] = useState<string | null>(null);

  useEffect(() => {
    return () => {
      if (audioUrl) URL.revokeObjectURL(audioUrl);
    };
  }, [audioUrl]);

  const handleLoad = async () => {
    setIsLoading(true);
    try {
      const url = await getRecordingAudioBlobUrl(meetingId);
      setAudioUrl(url);
    } catch (err) {
      const status = (err as { response?: { status?: number } })?.response?.status;
      if (status === 410) {
        const detail = await extractBlobApiError(
          err,
          "Audio rekaman ini sudah dihapus otomatis. Transkrip dan notulen tetap tersedia."
        );
        setDeletedMessage(detail);
        queryClient.invalidateQueries({ queryKey: ["meeting", meetingId] });
      } else {
        toast.error(await extractBlobApiError(err, "Gagal memuat rekaman audio."));
      }
    } finally {
      setIsLoading(false);
    }
  };

  if (deletedMessage) {
    return <p className="text-xs text-ink-500 leading-relaxed">{deletedMessage}</p>;
  }

  if (audioUrl) {
    return <audio controls src={audioUrl} className="w-full h-10" />;
  }

  return (
    <button
      onClick={handleLoad}
      disabled={isLoading}
      className="w-full flex items-center justify-center gap-2 py-2.5 px-4 rounded-xl border border-ink-200 text-ink-600 text-xs font-semibold hover:border-brand-300 hover:text-brand-700 transition disabled:opacity-60"
    >
      {isLoading ? (
        <><Loader2 size={14} className="animate-spin" /> Memuat rekaman...</>
      ) : (
        <><Play size={14} /> Putar Rekaman Asli</>
      )}
    </button>
  );
}
