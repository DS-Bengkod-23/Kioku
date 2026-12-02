"use client";

import React, { useEffect, useState } from "react";
import {
  AlertTriangle,
  Loader2,
  Mic,
  MonitorSpeaker,
  Moon,
  RefreshCw,
  Square,
} from "lucide-react";

import { cn } from "@/lib/utils";
import { canCaptureTabAudio, isMobileDevice } from "@/lib/recorder/capabilities";
import { useLiveRecorder, type LiveRecorderPhase, type RecordingMode } from "@/hooks/useLiveRecorder";
import DarkScreenOverlay from "@/components/recording/DarkScreenOverlay";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogTrigger,
} from "@/components/ui/alert-dialog";

interface Props {
  meetingId: string;
  onFinalized: () => void;
  // Dipanggil saat rekaman sedang berjalan/diproses, supaya halaman bisa mengunci
  // pilihan "Unggah file" selama itu.
  onBusyChange?: (busy: boolean) => void;
}

function formatDuration(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  return [h, m, s].map((n) => String(n).padStart(2, "0")).join(":");
}

const IDLE_PHASES: LiveRecorderPhase[] = ["idle", "error", "conflict", "tab-audio-missing"];

function announcement(phase: LiveRecorderPhase, retrying: boolean): string {
  switch (phase) {
    case "acquiring":
      return "Meminta izin perekaman.";
    case "recording":
      return retrying ? "Koneksi terputus, mengirim ulang rekaman." : "Rekaman berjalan.";
    case "finishing":
    case "finalizing":
      return "Rekaman dihentikan. Menggabungkan rekaman.";
    case "finalized":
      return "Rekaman selesai digabung. AI mulai memproses.";
    case "failed":
      return "Penggabungan rekaman gagal.";
    case "conflict":
      return "Ada rekaman sebelumnya yang belum diproses.";
    case "tab-audio-missing":
      return "Audio tab tidak ikut dibagikan.";
    case "error":
      return "Rekaman gagal.";
    default:
      return "";
  }
}

export default function LiveRecorder({ meetingId, onFinalized, onBusyChange }: Props) {
  const rec = useLiveRecorder(meetingId, { onFinalized });
  const [mode, setMode] = useState<RecordingMode>("in_person");
  const [darkMode, setDarkMode] = useState(false);
  // Deteksi browser hanya di klien (hindari beda hasil render SSR vs klien).
  const [env, setEnv] = useState<{ tabAudio: boolean; mobile: boolean } | null>(null);

  useEffect(() => {
    setEnv({ tabAudio: canCaptureTabAudio(), mobile: isMobileDevice() });
  }, []);

  const busy = !IDLE_PHASES.includes(rec.phase);
  useEffect(() => {
    onBusyChange?.(busy);
  }, [busy, onBusyChange]);

  useEffect(() => {
    if (rec.phase !== "recording") setDarkMode(false);
  }, [rec.phase]);

  const elapsedLabel = formatDuration(rec.elapsedMs);
  const maxLabel = rec.maxDurationMs > 0 ? formatDuration(rec.maxDurationMs) : null;
  const maxHours = rec.maxDurationMs / 3_600_000;
  const { confirmedCount, pendingCount, retrying } = rec.uploadState;

  const mobileWarning = env?.mobile ? (
    <p className="flex items-start gap-1.5 rounded-lg bg-amber-50 border border-amber-200 px-3 py-2 text-[11px] text-amber-700">
      <AlertTriangle size={13} className="mt-px shrink-0" aria-hidden="true" />
      Jangan kunci layar dan colokkan charger. Rekaman di browser berhenti kalau layar mati.
    </p>
  ) : null;

  return (
    <div className="space-y-3">
      <p className="sr-only" aria-live="polite" role="status">
        {announcement(rec.phase, retrying)}
      </p>

      {/* ============ Siap merekam ============ */}
      {(rec.phase === "idle" || rec.phase === "acquiring") && (
        <>
          <fieldset className="space-y-2" disabled={rec.phase === "acquiring"}>
            <legend className="text-[11px] font-medium text-slate-700 mb-2">Jenis rapat</legend>
            <div className="grid grid-cols-2 gap-2">
              <ModeOption
                checked={mode === "in_person"}
                onSelect={() => setMode("in_person")}
                icon={<Mic size={16} aria-hidden="true" />}
                label="Rapat tatap muka"
                hint="Mikrofon perangkat"
              />
              {env?.tabAudio && (
                <ModeOption
                  checked={mode === "online"}
                  onSelect={() => setMode("online")}
                  icon={<MonitorSpeaker size={16} aria-hidden="true" />}
                  label="Rapat online"
                  hint="Mikrofon + audio tab"
                />
              )}
            </div>
          </fieldset>

          {env && !env.tabAudio && (
            <p className="text-[10px] text-slate-500">
              Rekam rapat online (audio tab) hanya tersedia di Chrome atau Edge desktop. Di browser ini
              hanya mode tatap muka.
            </p>
          )}

          {mode === "online" && env?.tabAudio && (
            <div className="rounded-lg bg-indigo-50 border border-indigo-100 px-3 py-2 text-[11px] text-indigo-800 space-y-1">
              <p className="font-semibold">Setelah menekan Rekam:</p>
              <p>
                Pilih <strong>tab rapat</strong> dan centang <strong>&ldquo;Bagikan audio tab&rdquo;</strong>.
              </p>
              <p className="text-indigo-700/80">
                Buka Zoom, Teams, atau Meet di tab browser. Audio dari aplikasi desktop tidak bisa direkam.
              </p>
            </div>
          )}

          {mobileWarning}

          <button
            type="button"
            onClick={() => void rec.start(mode)}
            disabled={!rec.configReady || rec.phase === "acquiring"}
            className="w-full inline-flex items-center justify-center gap-2 rounded-xl bg-rose-600 hover:bg-rose-700 disabled:opacity-60 disabled:cursor-not-allowed text-white text-xs font-semibold py-2.5 transition"
          >
            {rec.phase === "acquiring" ? (
              <>
                <Loader2 size={14} className="animate-spin" aria-hidden="true" /> Meminta izin...
              </>
            ) : (
              <>
                <span className="h-2.5 w-2.5 rounded-full bg-white" aria-hidden="true" /> Rekam
              </>
            )}
          </button>
          {maxHours > 0 && (
            <p className="text-[10px] text-slate-500 text-center">
              Maks. {maxHours} jam · rekaman berhenti otomatis di batas ini
            </p>
          )}
        </>
      )}

      {/* ============ Audio tab tidak dibagikan ============ */}
      {rec.phase === "tab-audio-missing" && (
        <Notice tone="amber" title="Audio tab tidak ikut dibagikan">
          <p>{rec.errorMessage}</p>
          <div className="flex flex-wrap gap-2 pt-1">
            <ActionButton onClick={() => void rec.retryTabShare()}>Coba lagi</ActionButton>
            <ActionButton variant="secondary" onClick={() => void rec.continueMicOnly()}>
              Lanjut hanya mikrofon
            </ActionButton>
            <ActionButton variant="ghost" onClick={rec.cancelPending}>
              Batal
            </ActionButton>
          </div>
        </Notice>
      )}

      {/* ============ Sedang merekam ============ */}
      {rec.phase === "recording" && (
        <div className="space-y-3">
          <div className="rounded-xl border border-rose-200 bg-rose-50/60 p-4 text-center">
            <div className="flex items-center justify-center gap-2 text-[11px] font-bold uppercase tracking-wider text-rose-600">
              <span className="h-2.5 w-2.5 animate-pulse rounded-full bg-rose-600" aria-hidden="true" />
              Merekam
            </div>
            <p
              className="mt-1 font-mono text-3xl font-semibold tabular-nums text-slate-800"
              role="timer"
              aria-label={`Durasi rekaman ${elapsedLabel}`}
            >
              {elapsedLabel}
            </p>
            {maxLabel && <p className="text-[10px] text-slate-500">Batas {maxLabel}</p>}
            <p
              className={cn(
                "mt-2 text-[11px] flex items-center justify-center gap-1",
                retrying ? "text-amber-700" : "text-slate-500"
              )}
            >
              {retrying ? (
                <>
                  <RefreshCw size={12} className="animate-spin" aria-hidden="true" />
                  Koneksi terputus, mengirim ulang... ({pendingCount} potongan menunggu)
                </>
              ) : (
                <>
                  {confirmedCount} potongan terkirim
                  {pendingCount > 0 && ` · ${pendingCount} mengirim`}
                </>
              )}
            </p>
          </div>

          {rec.tabAudioLost && (
            <Notice tone="amber" title="Berbagi tab dihentikan">
              <p>Rekaman mikrofon tetap berjalan, tapi suara peserta online tidak lagi terekam.</p>
            </Notice>
          )}

          {mobileWarning}

          <div className="flex gap-2">
            {env?.mobile && (
              <button
                type="button"
                onClick={() => setDarkMode(true)}
                className="flex-1 inline-flex items-center justify-center gap-1.5 rounded-xl border border-slate-200 bg-white hover:bg-slate-50 text-slate-700 text-xs font-medium py-2.5 transition"
              >
                <Moon size={14} aria-hidden="true" /> Layar gelap
              </button>
            )}
            <AlertDialog>
              <AlertDialogTrigger asChild>
                <button
                  type="button"
                  className="flex-1 inline-flex items-center justify-center gap-1.5 rounded-xl bg-slate-900 hover:bg-slate-800 text-white text-xs font-semibold py-2.5 transition"
                >
                  <Square size={12} fill="currentColor" aria-hidden="true" /> Selesai
                </button>
              </AlertDialogTrigger>
              <AlertDialogContent>
                <AlertDialogHeader>
                  <AlertDialogTitle>Selesaikan rekaman?</AlertDialogTitle>
                  <AlertDialogDescription>
                    Rekaman berdurasi {elapsedLabel} akan dihentikan dan diproses AI menjadi notulen.
                    Rekaman tidak bisa dilanjutkan setelah ini.
                  </AlertDialogDescription>
                </AlertDialogHeader>
                <AlertDialogFooter>
                  <AlertDialogCancel>Lanjut merekam</AlertDialogCancel>
                  <AlertDialogAction onClick={rec.finish}>Ya, selesai</AlertDialogAction>
                </AlertDialogFooter>
              </AlertDialogContent>
            </AlertDialog>
          </div>
        </div>
      )}

      {/* ============ Menggabungkan ============ */}
      {(rec.phase === "finishing" || rec.phase === "finalizing" || rec.phase === "finalized") && (
        <div className="rounded-xl border border-slate-200 bg-slate-50 p-4 text-center space-y-1">
          <Loader2 size={20} className="mx-auto animate-spin text-indigo-600" aria-hidden="true" />
          <p className="text-xs font-semibold text-slate-700">
            {rec.phase === "finishing" && pendingCount > 0
              ? `Mengirim sisa rekaman (${pendingCount} potongan)...`
              : rec.phase === "finalized"
                ? "Rekaman siap, AI mulai memproses..."
                : "Menggabungkan rekaman..."}
          </p>
          {rec.elapsedMs > 0 && <p className="text-[10px] text-slate-500">Durasi {elapsedLabel}</p>}
          {retrying && (
            <p className="text-[11px] text-amber-700">Koneksi terputus, mengirim ulang...</p>
          )}
        </div>
      )}

      {rec.stopNotice && rec.phase !== "idle" && (
        <p className="text-[11px] text-amber-700">{rec.stopNotice}</p>
      )}

      {/* ============ Gagal digabung (bisa dicoba ulang) ============ */}
      {rec.phase === "failed" && (
        <Notice tone="rose" title="Penggabungan rekaman gagal">
          {rec.errorMessage && <p className="break-words">{rec.errorMessage}</p>}
          <p className="text-rose-500/90">Potongan yang sudah terkirim tetap tersimpan di server.</p>
          <div className="flex flex-wrap gap-2 pt-1">
            <ActionButton onClick={rec.retryFinish}>Coba lagi</ActionButton>
            <ActionButton variant="ghost" onClick={rec.reset}>
              Tutup
            </ActionButton>
          </div>
        </Notice>
      )}

      {/* ============ Sesi sebelumnya menggantung ============ */}
      {rec.phase === "conflict" && rec.conflict && (
        <Notice tone="amber" title="Ada rekaman sebelumnya yang belum diproses">
          <p>{rec.errorMessage}</p>
          {rec.conflict.chunkCount > 0 ? (
            <>
              <p>
                Server sudah menerima {rec.conflict.chunkCount} potongan dari rekaman itu (mis. tab
                sebelumnya tertutup). Proses dulu rekaman tersebut menjadi notulen.
              </p>
              <div className="flex flex-wrap gap-2 pt-1">
                <ActionButton onClick={rec.processPrevious}>Proses rekaman sebelumnya</ActionButton>
                <ActionButton variant="ghost" onClick={rec.reset}>
                  Kembali
                </ActionButton>
              </div>
            </>
          ) : (
            <>
              <p>
                Rekaman itu belum punya audio yang terkirim. Tunggu beberapa menit sampai server
                membersihkannya, lalu coba rekam lagi.
              </p>
              <div className="pt-1">
                <ActionButton variant="ghost" onClick={rec.reset}>
                  Kembali
                </ActionButton>
              </div>
            </>
          )}
        </Notice>
      )}

      {/* ============ Error lain ============ */}
      {rec.phase === "error" && (
        <Notice tone="rose" title="Rekaman tidak bisa dilanjutkan">
          {rec.errorMessage && <p className="break-words">{rec.errorMessage}</p>}
          <div className="pt-1">
            <ActionButton onClick={rec.reset}>Coba lagi</ActionButton>
          </div>
        </Notice>
      )}

      {darkMode && rec.phase === "recording" && (
        <DarkScreenOverlay elapsedLabel={elapsedLabel} onExit={() => setDarkMode(false)} />
      )}
    </div>
  );
}

// ------------------------------------------------------------------ bagian kecil

function ModeOption({
  checked,
  onSelect,
  icon,
  label,
  hint,
}: {
  checked: boolean;
  onSelect: () => void;
  icon: React.ReactNode;
  label: string;
  hint: string;
}) {
  return (
    <label
      className={cn(
        "flex cursor-pointer flex-col items-start gap-1 rounded-xl border p-3 transition has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-indigo-400",
        checked
          ? "border-indigo-500 bg-indigo-50 text-indigo-700"
          : "border-slate-200 bg-white text-slate-600 hover:border-indigo-300"
      )}
    >
      <input
        type="radio"
        name="recording-mode"
        className="sr-only"
        checked={checked}
        onChange={onSelect}
      />
      {icon}
      <span className="text-[11px] font-semibold">{label}</span>
      <span className="text-[10px] text-slate-500">{hint}</span>
    </label>
  );
}

function Notice({
  tone,
  title,
  children,
}: {
  tone: "amber" | "rose";
  title: string;
  children: React.ReactNode;
}) {
  return (
    <div
      role="alert"
      className={cn(
        "rounded-xl border p-4 text-[11px] space-y-1.5",
        tone === "amber"
          ? "bg-amber-50 border-amber-200 text-amber-800"
          : "bg-rose-50 border-rose-200 text-rose-700"
      )}
    >
      <p className="text-xs font-bold">{title}</p>
      {children}
    </div>
  );
}

function ActionButton({
  onClick,
  children,
  variant = "primary",
}: {
  onClick: () => void;
  children: React.ReactNode;
  variant?: "primary" | "secondary" | "ghost";
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={cn(
        "rounded-lg px-3 py-1.5 text-[11px] font-semibold transition",
        variant === "primary" && "bg-indigo-600 hover:bg-indigo-700 text-white",
        variant === "secondary" && "bg-white border border-slate-200 hover:bg-slate-50 text-slate-700",
        variant === "ghost" && "text-slate-600 hover:text-slate-800 underline"
      )}
    >
      {children}
    </button>
  );
}
