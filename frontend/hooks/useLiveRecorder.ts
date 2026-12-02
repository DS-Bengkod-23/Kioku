import { useCallback, useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";

import {
  finishRecordingSession,
  getRecordingSession,
  putRecordingChunk,
  startRecordingSession,
} from "@/lib/api";
import { extractApiError } from "@/lib/utils";
import { useAppConfig } from "@/hooks/useAppConfig";
import { pickMimeType } from "@/lib/recorder/capabilities";
import {
  MicPermissionError,
  MicUnavailableError,
  TabAudioMissingError,
  TabShareCancelledError,
  getMicStream,
  getTabStream,
  mixStreams,
  stopStream,
  type MixedAudio,
} from "@/lib/recorder/audioSources";
import {
  ChunkUploader,
  UploadHaltedError,
  type UploaderState,
} from "@/lib/recorder/chunkUploader";
import type { ActiveSessionConflict, MissingChunksConflict } from "@/types";

export type RecordingMode = "in_person" | "online";

export type LiveRecorderPhase =
  | "idle"
  | "acquiring" // minta izin mikrofon / berbagi tab, membuka sesi
  | "tab-audio-missing" // tab dibagikan tanpa audio: coba lagi atau lanjut mikrofon saja
  | "recording"
  | "finishing" // menghentikan perekam, mengirim sisa potongan, memanggil finish
  | "finalizing" // backend menggabungkan & mengonversi (polling status sesi)
  | "finalized"
  | "failed" // finish/penggabungan gagal — bisa dicoba ulang
  | "conflict" // sudah ada sesi aktif (mis. tab sebelumnya crash)
  | "error"; // gagal sebelum/selama merekam, tidak bisa dilanjutkan

export interface SessionConflict {
  sessionId: string;
  chunkCount: number;
}

type StopReason = "user" | "duration" | "limit" | "mic-ended" | "recorder-error";

const INITIAL_UPLOAD_STATE: UploaderState = {
  confirmedCount: 0,
  pendingCount: 0,
  retrying: false,
  halted: null,
  lastError: null,
};

const FINISH_NETWORK_RETRIES = 4;
const FINISH_MISSING_RETRIES = 3;

function httpStatus(err: unknown): number | undefined {
  return (err as { response?: { status?: number } })?.response?.status;
}

function responseData<T>(err: unknown): Partial<T> | undefined {
  return (err as { response?: { data?: Partial<T> } })?.response?.data;
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

interface Options {
  onFinalized?: () => void;
}

export function useLiveRecorder(meetingId: string, { onFinalized }: Options = {}) {
  const queryClient = useQueryClient();
  const { data: config } = useAppConfig();

  const [phase, setPhase] = useState<LiveRecorderPhase>("idle");
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [elapsedMs, setElapsedMs] = useState(0);
  const [uploadState, setUploadState] = useState<UploaderState>(INITIAL_UPLOAD_STATE);
  const [tabAudioLost, setTabAudioLost] = useState(false);
  const [conflict, setConflict] = useState<SessionConflict | null>(null);
  const [sessionId, setSessionId] = useState<string | null>(null);
  const [stopNotice, setStopNotice] = useState<string | null>(null);

  const phaseRef = useRef<LiveRecorderPhase>("idle");
  const recorderRef = useRef<MediaRecorder | null>(null);
  const micRef = useRef<MediaStream | null>(null);
  const tabRef = useRef<MediaStream | null>(null);
  const mixRef = useRef<MixedAudio | null>(null);
  const uploaderRef = useRef<ChunkUploader | null>(null);
  const sessionIdRef = useRef<string | null>(null);
  const nextIndexRef = useRef(0);
  const startedAtRef = useRef<number | null>(null);
  const wakeLockRef = useRef<WakeLockSentinel | null>(null);
  const finishTotalRef = useRef<number>(0);
  const stoppingRef = useRef(false);
  const finalizeStartRef = useRef<number | null>(null);
  const onFinalizedRef = useRef(onFinalized);
  onFinalizedRef.current = onFinalized;

  const go = useCallback((next: LiveRecorderPhase) => {
    phaseRef.current = next;
    setPhase(next);
  }, []);

  const chunkSeconds = config?.recording_chunk_seconds ?? 0;
  const maxDurationMs = (config?.max_audio_duration_hours ?? 0) * 60 * 60 * 1000;

  // ---------------------------------------------------------------- wake lock
  const acquireWakeLock = useCallback(async () => {
    if (typeof navigator === "undefined" || !("wakeLock" in navigator)) return;
    try {
      wakeLockRef.current = await navigator.wakeLock.request("screen");
    } catch {
      // Ditolak (mis. baterai hemat daya) — peringatan "jangan kunci layar" tetap tampil.
    }
  }, []);

  const releaseWakeLock = useCallback(() => {
    wakeLockRef.current?.release().catch(() => {});
    wakeLockRef.current = null;
  }, []);

  // Wake lock dilepas otomatis oleh browser saat tab disembunyikan; minta lagi
  // begitu tab kembali terlihat selama masih merekam.
  useEffect(() => {
    const onVisible = () => {
      if (document.visibilityState === "visible" && phaseRef.current === "recording") {
        void acquireWakeLock();
      }
    };
    document.addEventListener("visibilitychange", onVisible);
    return () => document.removeEventListener("visibilitychange", onVisible);
  }, [acquireWakeLock]);

  // ---------------------------------------------------------------- media cleanup
  const releaseMedia = useCallback(() => {
    stopStream(micRef.current);
    stopStream(tabRef.current);
    mixRef.current?.close();
    micRef.current = null;
    tabRef.current = null;
    mixRef.current = null;
    releaseWakeLock();
  }, [releaseWakeLock]);

  const stopRecorder = useCallback(async () => {
    const recorder = recorderRef.current;
    if (!recorder || recorder.state === "inactive") return;
    // Potongan terakhir dikirim lewat ondataavailable SEBELUM event "stop".
    await new Promise<void>((resolve) => {
      recorder.addEventListener("stop", () => resolve(), { once: true });
      try {
        recorder.stop();
      } catch {
        resolve();
      }
    });
  }, []);

  // ---------------------------------------------------------------- finish
  const fail = useCallback(
    (message: string) => {
      setErrorMessage(message);
      go("failed");
    },
    [go]
  );

  // Memanggil finish sampai backend menerima (202). Menangani:
  // - 409 missing_indices → kirim ulang dari memori; kalau blob tidak ada (memproses
  //   sesi lama setelah crash), pakai potongan berurutan sebelum celah pertama.
  // - galat jaringan/5xx → dicoba ulang beberapa kali dengan jeda.
  const submitFinish = useCallback(
    async (sid: string, total: number) => {
      go("finishing");
      setErrorMessage(null);
      let currentTotal = total;
      let missingRounds = 0;
      let networkRounds = 0;
      // eslint-disable-next-line no-constant-condition
      while (true) {
        finishTotalRef.current = currentTotal;
        if (currentTotal < 1) {
          fail("Belum ada potongan audio yang diterima server, jadi tidak ada yang bisa diproses.");
          return;
        }
        try {
          await finishRecordingSession(meetingId, sid, currentTotal);
          finalizeStartRef.current = Date.now();
          go("finalizing");
          return;
        } catch (err) {
          const status = httpStatus(err);
          const missing = responseData<MissingChunksConflict>(err)?.missing_indices;
          if (status === 409 && Array.isArray(missing) && missing.length > 0) {
            if (missingRounds >= FINISH_MISSING_RETRIES) {
              fail(extractApiError(err, "Sebagian potongan rekaman tidak sampai ke server."));
              return;
            }
            missingRounds++;
            const uploader = uploaderRef.current;
            if (uploader && uploader.resend(missing)) {
              try {
                await uploader.drain();
              } catch {
                currentTotal = uploader.contiguousConfirmed();
              }
            } else {
              currentTotal = Math.min(...missing);
            }
            continue;
          }
          if ((status === undefined || status >= 500) && networkRounds < FINISH_NETWORK_RETRIES) {
            networkRounds++;
            await sleep(1000 * 2 ** networkRounds);
            continue;
          }
          fail(extractApiError(err, "Gagal menyelesaikan rekaman. Coba lagi."));
          return;
        }
      }
    },
    [meetingId, go, fail]
  );

  const finishRecording = useCallback(
    async (reason: StopReason) => {
      if (stoppingRef.current) return;
      stoppingRef.current = true;
      const sid = sessionIdRef.current;
      const uploader = uploaderRef.current;
      go("finishing");

      await stopRecorder();
      releaseMedia();
      if (startedAtRef.current) setElapsedMs(Date.now() - startedAtRef.current);

      if (reason === "duration") {
        setStopNotice("Batas durasi rekaman tercapai, rekaman dihentikan otomatis.");
      } else if (reason === "mic-ended") {
        setStopNotice("Mikrofon terputus, rekaman dihentikan.");
      } else if (reason === "recorder-error") {
        setStopNotice("Perekam browser berhenti tiba-tiba. Bagian yang sudah terkirim tetap diproses.");
      }

      if (!sid || !uploader) {
        fail("Sesi rekaman tidak ditemukan.");
        return;
      }

      let total: number;
      if (reason === "limit") {
        uploader.dropPending();
        total = uploader.contiguousConfirmed();
      } else {
        try {
          await uploader.drain();
          total = uploader.contiguousConfirmed();
        } catch (err) {
          if (err instanceof UploadHaltedError && err.reason === "limit") {
            uploader.dropPending();
            total = uploader.contiguousConfirmed();
            setStopNotice("Rekaman melewati batas server. Bagian sebelumnya tetap diproses.");
          } else {
            const cause = err instanceof UploadHaltedError ? err.cause : err;
            setErrorMessage(extractApiError(cause, "Pengiriman rekaman gagal."));
            go("error");
            return;
          }
        }
      }
      await submitFinish(sid, total);
    },
    [go, stopRecorder, releaseMedia, submitFinish, fail]
  );

  // Ref supaya callback MediaRecorder/uploader yang dibuat sekali selalu memanggil
  // versi terbaru.
  const finishRecordingRef = useRef(finishRecording);
  finishRecordingRef.current = finishRecording;

  // ---------------------------------------------------------------- start
  const beginRecording = useCallback(
    async (mic: MediaStream, tab: MediaStream | null) => {
      const mimeType = pickMimeType();
      if (!mimeType || !config) {
        stopStream(mic);
        stopStream(tab);
        setErrorMessage("Browser ini tidak bisa merekam audio.");
        go("error");
        return;
      }
      micRef.current = mic;
      tabRef.current = tab;

      let sid: string;
      try {
        const session = await startRecordingSession(meetingId, mimeType);
        sid = session.session_id;
      } catch (err) {
        releaseMedia();
        const data = responseData<ActiveSessionConflict>(err);
        if (httpStatus(err) === 409 && data?.session_id) {
          setConflict({ sessionId: data.session_id, chunkCount: data.chunk_count ?? 0 });
          setErrorMessage(extractApiError(err, "Sudah ada sesi rekaman aktif untuk meeting ini."));
          go("conflict");
          return;
        }
        setErrorMessage(extractApiError(err, "Gagal memulai rekaman."));
        go("error");
        return;
      }

      sessionIdRef.current = sid;
      setSessionId(sid);
      nextIndexRef.current = 0;
      stoppingRef.current = false;
      setUploadState(INITIAL_UPLOAD_STATE);
      setTabAudioLost(false);
      setStopNotice(null);

      const uploader = new ChunkUploader(
        (index, chunk, signal) => putRecordingChunk(meetingId, sid, index, chunk, signal),
        (state) => {
          setUploadState(state);
          if (state.halted === "limit" && phaseRef.current === "recording") {
            setStopNotice("Rekaman melewati batas server. Bagian sebelumnya tetap diproses.");
            void finishRecordingRef.current("limit");
          } else if (state.halted === "fatal" && phaseRef.current === "recording") {
            // Sesi tidak lagi menerima potongan (mis. sudah ditandai terlantar).
            stoppingRef.current = true;
            void stopRecorder().then(() => {
              releaseMedia();
              setErrorMessage(extractApiError(state.lastError, "Pengiriman rekaman dihentikan server."));
              go("error");
            });
          }
        }
      );
      uploaderRef.current = uploader;

      const mixed = mixStreams(mic, tab);
      mixRef.current = mixed;

      let recorder: MediaRecorder;
      try {
        recorder = new MediaRecorder(mixed.stream, { mimeType, audioBitsPerSecond: 64000 });
      } catch {
        recorder = new MediaRecorder(mixed.stream);
      }
      recorderRef.current = recorder;

      recorder.ondataavailable = (e) => {
        // Blob kosong dilewati tanpa memakai indeks, supaya indeks tidak bolong
        // (backend menolak potongan kosong).
        if (e.data && e.data.size > 0) {
          uploader.enqueue(nextIndexRef.current++, e.data);
        }
      };
      recorder.onerror = () => {
        if (phaseRef.current === "recording") void finishRecordingRef.current("recorder-error");
      };

      tab?.getTracks().forEach((track) =>
        track.addEventListener("ended", () => {
          if (phaseRef.current !== "recording") return;
          setTabAudioLost(true);
          toast.warning(
            "Berbagi tab dihentikan. Rekaman mikrofon tetap berjalan, tapi suara peserta online tidak lagi terekam."
          );
        })
      );
      mic.getAudioTracks().forEach((track) =>
        track.addEventListener("ended", () => {
          if (phaseRef.current === "recording") void finishRecordingRef.current("mic-ended");
        })
      );

      recorder.start(Math.max(1, chunkSeconds) * 1000);
      startedAtRef.current = Date.now();
      setElapsedMs(0);
      go("recording");
      void acquireWakeLock();
    },
    [config, meetingId, chunkSeconds, go, releaseMedia, stopRecorder, acquireWakeLock]
  );

  const start = useCallback(
    async (mode: RecordingMode) => {
      if (phaseRef.current === "acquiring" || phaseRef.current === "recording") return;
      setErrorMessage(null);
      setConflict(null);
      go("acquiring");

      let mic: MediaStream;
      try {
        mic = await getMicStream();
      } catch (err) {
        setErrorMessage(
          err instanceof MicPermissionError || err instanceof MicUnavailableError
            ? err.message
            : "Tidak bisa mengakses mikrofon."
        );
        go("error");
        return;
      }

      if (mode === "online") {
        try {
          const tab = await getTabStream();
          await beginRecording(mic, tab);
        } catch (err) {
          if (err instanceof TabAudioMissingError) {
            // Mikrofon disimpan dulu: user bisa memilih lanjut hanya dengan mikrofon.
            micRef.current = mic;
            setErrorMessage(err.message);
            go("tab-audio-missing");
            return;
          }
          stopStream(mic);
          if (err instanceof TabShareCancelledError) {
            setErrorMessage(null);
            go("idle");
            toast.info("Berbagi tab dibatalkan. Rekaman belum dimulai.");
            return;
          }
          setErrorMessage("Tidak bisa berbagi tab rapat.");
          go("error");
        }
        return;
      }

      await beginRecording(mic, null);
    },
    [go, beginRecording]
  );

  const retryTabShare = useCallback(async () => {
    const mic = micRef.current;
    if (!mic) {
      await start("online");
      return;
    }
    go("acquiring");
    try {
      const tab = await getTabStream();
      await beginRecording(mic, tab);
    } catch (err) {
      if (err instanceof TabAudioMissingError) {
        setErrorMessage(err.message);
        go("tab-audio-missing");
        return;
      }
      stopStream(mic);
      micRef.current = null;
      setErrorMessage(null);
      go("idle");
      if (err instanceof TabShareCancelledError) toast.info("Berbagi tab dibatalkan. Rekaman belum dimulai.");
    }
  }, [start, go, beginRecording]);

  const continueMicOnly = useCallback(async () => {
    const mic = micRef.current;
    if (!mic) {
      await start("in_person");
      return;
    }
    go("acquiring");
    await beginRecording(mic, null);
  }, [start, go, beginRecording]);

  const cancelPending = useCallback(() => {
    releaseMedia();
    setErrorMessage(null);
    go("idle");
  }, [releaseMedia, go]);

  const finish = useCallback(() => {
    if (phaseRef.current === "recording") void finishRecording("user");
  }, [finishRecording]);

  const retryFinish = useCallback(() => {
    const sid = sessionIdRef.current;
    if (!sid) return;
    void submitFinish(sid, finishTotalRef.current);
  }, [submitFinish]);

  // Memproses sesi yang menggantung (tab sebelumnya crash/ditutup). Blob-nya tidak
  // ada di memori, jadi yang diproses hanya potongan yang sudah diterima server.
  const processPrevious = useCallback(() => {
    if (!conflict) return;
    uploaderRef.current?.dispose();
    uploaderRef.current = null;
    sessionIdRef.current = conflict.sessionId;
    setSessionId(conflict.sessionId);
    setStopNotice(null);
    void submitFinish(conflict.sessionId, conflict.chunkCount);
  }, [conflict, submitFinish]);

  const reset = useCallback(() => {
    uploaderRef.current?.dispose();
    uploaderRef.current = null;
    recorderRef.current = null;
    sessionIdRef.current = null;
    startedAtRef.current = null;
    stoppingRef.current = false;
    releaseMedia();
    setSessionId(null);
    setConflict(null);
    setErrorMessage(null);
    setStopNotice(null);
    setTabAudioLost(false);
    setUploadState(INITIAL_UPLOAD_STATE);
    setElapsedMs(0);
    go("idle");
  }, [releaseMedia, go]);

  // ---------------------------------------------------------------- timer & batas durasi
  useEffect(() => {
    if (phase !== "recording") return;
    const tick = () => {
      if (!startedAtRef.current) return;
      // Dihitung dari jam dinding, bukan menjumlah interval, supaya tidak meleset
      // saat tab di background (setInterval diperlambat browser).
      const elapsed = Date.now() - startedAtRef.current;
      setElapsedMs(elapsed);
      if (maxDurationMs > 0 && elapsed >= maxDurationMs) {
        void finishRecordingRef.current("duration");
      }
    };
    tick();
    const interval = setInterval(tick, 1000);
    return () => clearInterval(interval);
  }, [phase, maxDurationMs]);

  // ---------------------------------------------------------------- peringatan tutup tab
  const hasUnsent = uploadState.pendingCount > 0;
  const guardUnload = phase === "recording" || phase === "finishing" || (hasUnsent && phase !== "error");
  useEffect(() => {
    if (!guardUnload) return;
    const handler = (e: BeforeUnloadEvent) => {
      e.preventDefault();
      e.returnValue = "";
    };
    window.addEventListener("beforeunload", handler);
    return () => window.removeEventListener("beforeunload", handler);
  }, [guardUnload]);

  // ---------------------------------------------------------------- polling status sesi
  const pollMaxMs = (config?.recording_poll_max_minutes ?? 0) * 60 * 1000;
  const sessionQuery = useQuery({
    queryKey: ["recording-session", meetingId, sessionId],
    queryFn: () => getRecordingSession(meetingId, sessionId as string),
    enabled: phase === "finalizing" && !!sessionId && !!config,
    refetchInterval: () =>
      config ? config.recording_poll_interval_seconds * 1000 : false,
    gcTime: 0,
  });

  const sessionStatus = sessionQuery.data?.status;
  const sessionError = sessionQuery.data?.error_message;
  const sessionDataUpdatedAt = sessionQuery.dataUpdatedAt;
  useEffect(() => {
    if (phaseRef.current !== "finalizing" || !sessionStatus) return;
    if (sessionStatus === "finalized") {
      uploaderRef.current?.dispose();
      uploaderRef.current = null;
      go("finalized");
      queryClient.invalidateQueries({ queryKey: ["meeting", meetingId] });
      queryClient.invalidateQueries({ queryKey: ["recording-status", meetingId] });
      onFinalizedRef.current?.();
    } else if (sessionStatus === "failed") {
      fail(sessionError || "Penggabungan rekaman gagal.");
    } else if (sessionStatus === "abandoned") {
      setErrorMessage("Sesi rekaman ini sudah dibuang oleh server. Mulai rekaman baru.");
      go("error");
    } else if (
      pollMaxMs > 0 &&
      finalizeStartRef.current &&
      Date.now() - finalizeStartRef.current > pollMaxMs
    ) {
      fail("Penggabungan rekaman berjalan lebih lama dari biasanya.");
    }
  }, [sessionStatus, sessionError, sessionDataUpdatedAt, pollMaxMs, meetingId, queryClient, go, fail]);

  // ---------------------------------------------------------------- unmount
  useEffect(() => {
    return () => {
      const recorder = recorderRef.current;
      if (recorder && recorder.state !== "inactive") {
        try {
          recorder.stop();
        } catch {
          /* abaikan */
        }
      }
      uploaderRef.current?.dispose();
      stopStream(micRef.current);
      stopStream(tabRef.current);
      mixRef.current?.close();
      wakeLockRef.current?.release().catch(() => {});
    };
  }, []);

  return {
    phase,
    errorMessage,
    stopNotice,
    elapsedMs,
    maxDurationMs,
    uploadState,
    tabAudioLost,
    conflict,
    configReady: !!config,
    start,
    retryTabShare,
    continueMicOnly,
    cancelPending,
    finish,
    retryFinish,
    processPrevious,
    reset,
  };
}
